use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, OnceLock};

use crate::error::TpuError;
use crate::ffi::*;
use crate::EDGETPU_SIGNATURE;

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

/// Spécification d'un tenseur d'entrée ou de sortie.
#[derive(Debug, Clone)]
pub struct TensorSpec {
    pub name: String,
    pub dims: Vec<i32>,
    pub ty: TfLiteType,
    pub bytes: usize,
    pub scale: f32,
    pub zero_point: i32,
}

struct Library {
    handle: *mut c_void,
}

// Un handle `dlopen` reste valide pour la durée du processus et `dlsym` est
// thread-safe. Aucun `dlclose` n'est effectué : les bibliothèques C++ (TFLite,
// libedgetpu, CUDA) peuvent exposer des destructeurs statiques ou un état
// matériel qui ne supporte pas un déchargement/rechargement.
unsafe impl Send for Library {}
unsafe impl Sync for Library {}

/// Cache process-global des bibliothèques natives : un même chemin n'est
/// ouvert qu'une fois et n'est jamais refermé.
static LIBRARIES: OnceLock<Mutex<HashMap<PathBuf, &'static Library>>> = OnceLock::new();

impl Library {
    fn open(path: &Path) -> Result<&'static Library, TpuError> {
        let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let cache = LIBRARIES.get_or_init(|| Mutex::new(HashMap::new()));
        let mut libraries = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(library) = libraries.get(&key) {
            return Ok(*library);
        }
        let cpath = CString::new(path.as_os_str().as_bytes())?;
        let handle = unsafe { dlopen(cpath.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
        if handle.is_null() {
            return Err(TpuError::DlOpen {
                path: path.to_path_buf(),
                message: last_dl_error(),
            });
        }
        let library: &'static Library = Box::leak(Box::new(Library { handle }));
        libraries.insert(key, library);
        Ok(library)
    }

    /// Résout un symbole vers un type de fonction C. L'appelant doit fournir
    /// une signature ABI exacte et ne l'utiliser qu'avec un handle vivant.
    unsafe fn symbol<T: Copy>(&self, name: &str) -> Result<T, TpuError> {
        assert_eq!(
            std::mem::size_of::<T>(),
            std::mem::size_of::<*mut c_void>(),
            "un symbole doit tenir dans un pointeur"
        );
        let cname = CString::new(name)?;
        unsafe { dlerror() };
        let raw = unsafe { dlsym(self.handle, cname.as_ptr()) };
        if raw.is_null() {
            return Err(TpuError::Symbol {
                name: name.to_string(),
                message: last_dl_error(),
            });
        }
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&raw) })
    }
}

fn last_dl_error() -> String {
    let ptr = unsafe { dlerror() };
    if ptr.is_null() {
        "erreur inconnue".to_string()
    } else {
        let message = unsafe { CStr::from_ptr(ptr) };
        message.to_string_lossy().into_owned()
    }
}

struct TfliteApi {
    model_create_from_file: FnModelCreateFromFile,
    model_delete: FnModelDelete,
    options_create: FnOptionsCreate,
    options_delete: FnOptionsDelete,
    options_set_num_threads: FnOptionsSetNumThreads,
    options_add_delegate: FnOptionsAddDelegate,
    interpreter_create: FnInterpreterCreate,
    interpreter_delete: FnInterpreterDelete,
    allocate_tensors: FnInterpreterAllocateTensors,
    invoke: FnInterpreterInvoke,
    input_count: FnInterpreterGetInputCount,
    output_count: FnInterpreterGetOutputCount,
    input_tensor: FnInterpreterGetInputTensor,
    output_tensor: FnInterpreterGetOutputTensor,
    tensor_type: FnTensorType,
    tensor_num_dims: FnTensorNumDims,
    tensor_dim: FnTensorDim,
    tensor_byte_size: FnTensorByteSize,
    tensor_name: FnTensorName,
    tensor_quantization: FnTensorQuantizationParams,
    tensor_copy_from: FnTensorCopyFromBuffer,
    tensor_copy_to: FnTensorCopyToBuffer,
    _lib: &'static Library,
}

impl TfliteApi {
    fn load(path: &Path) -> Result<Self, TpuError> {
        let lib = Library::open(path)?;
        Ok(Self {
            model_create_from_file: unsafe { lib.symbol("TfLiteModelCreateFromFile") }?,
            model_delete: unsafe { lib.symbol("TfLiteModelDelete") }?,
            options_create: unsafe { lib.symbol("TfLiteInterpreterOptionsCreate") }?,
            options_delete: unsafe { lib.symbol("TfLiteInterpreterOptionsDelete") }?,
            options_set_num_threads: unsafe {
                lib.symbol("TfLiteInterpreterOptionsSetNumThreads")
            }?,
            options_add_delegate: unsafe { lib.symbol("TfLiteInterpreterOptionsAddDelegate") }?,
            interpreter_create: unsafe { lib.symbol("TfLiteInterpreterCreate") }?,
            interpreter_delete: unsafe { lib.symbol("TfLiteInterpreterDelete") }?,
            allocate_tensors: unsafe { lib.symbol("TfLiteInterpreterAllocateTensors") }?,
            invoke: unsafe { lib.symbol("TfLiteInterpreterInvoke") }?,
            input_count: unsafe { lib.symbol("TfLiteInterpreterGetInputTensorCount") }?,
            output_count: unsafe { lib.symbol("TfLiteInterpreterGetOutputTensorCount") }?,
            input_tensor: unsafe { lib.symbol("TfLiteInterpreterGetInputTensor") }?,
            output_tensor: unsafe { lib.symbol("TfLiteInterpreterGetOutputTensor") }?,
            tensor_type: unsafe { lib.symbol("TfLiteTensorType") }?,
            tensor_num_dims: unsafe { lib.symbol("TfLiteTensorNumDims") }?,
            tensor_dim: unsafe { lib.symbol("TfLiteTensorDim") }?,
            tensor_byte_size: unsafe { lib.symbol("TfLiteTensorByteSize") }?,
            tensor_name: unsafe { lib.symbol("TfLiteTensorName") }?,
            tensor_quantization: unsafe { lib.symbol("TfLiteTensorQuantizationParams") }?,
            tensor_copy_from: unsafe { lib.symbol("TfLiteTensorCopyFromBuffer") }?,
            tensor_copy_to: unsafe { lib.symbol("TfLiteTensorCopyToBuffer") }?,
            _lib: lib,
        })
    }
}

struct EdgetpuApi {
    list_devices: FnEdgetpuListDevices,
    free_devices: FnEdgetpuFreeDevices,
    create_delegate: FnEdgetpuCreateDelegate,
    free_delegate: FnEdgetpuFreeDelegate,
    version: FnEdgetpuVersion,
    _lib: &'static Library,
}

struct DeviceEntry {
    device_type: EdgetpuDeviceType,
    path: String,
}

impl EdgetpuApi {
    fn load(path: &Path) -> Result<Self, TpuError> {
        let lib = Library::open(path)?;
        Ok(Self {
            list_devices: unsafe { lib.symbol("edgetpu_list_devices") }?,
            free_devices: unsafe { lib.symbol("edgetpu_free_devices") }?,
            create_delegate: unsafe { lib.symbol("edgetpu_create_delegate") }?,
            free_delegate: unsafe { lib.symbol("edgetpu_free_delegate") }?,
            version: unsafe { lib.symbol("edgetpu_version") }?,
            _lib: lib,
        })
    }

    fn devices(&self) -> Vec<DeviceEntry> {
        let mut count = 0usize;
        let devices = unsafe { (self.list_devices)(&mut count) };
        if devices.is_null() {
            return Vec::new();
        }
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let device = unsafe { &*devices.add(index) };
            let path = if device.path.is_null() {
                String::new()
            } else {
                let value = unsafe { CStr::from_ptr(device.path) };
                value.to_string_lossy().into_owned()
            };
            entries.push(DeviceEntry {
                device_type: device.device_type,
                path,
            });
        }
        unsafe { (self.free_devices)(devices) };
        entries
    }

    fn detect_device_type(&self) -> Option<EdgetpuDeviceType> {
        self.devices()
            .into_iter()
            .map(|device| device.device_type)
            .find(|device_type| matches!(*device_type, EDGETPU_APEX_PCI | EDGETPU_APEX_USB))
    }
}

fn resolve_device_type(
    requested: Option<EdgetpuDeviceType>,
    detected: Option<EdgetpuDeviceType>,
) -> EdgetpuDeviceType {
    let valid =
        |device_type: EdgetpuDeviceType| matches!(device_type, EDGETPU_APEX_PCI | EDGETPU_APEX_USB);
    requested
        .filter(|device_type| valid(*device_type))
        .or_else(|| detected.filter(|device_type| valid(*device_type)))
        .unwrap_or(EDGETPU_APEX_PCI)
}

unsafe fn read_spec(api: &TfliteApi, tensor: *const TfLiteTensor) -> TensorSpec {
    let num_dims = unsafe { (api.tensor_num_dims)(tensor) };
    let mut dims = Vec::with_capacity(num_dims.max(0) as usize);
    for index in 0..num_dims {
        dims.push(unsafe { (api.tensor_dim)(tensor, index) });
    }

    let name_ptr = unsafe { (api.tensor_name)(tensor) };
    let name = if name_ptr.is_null() {
        String::new()
    } else {
        let value = unsafe { CStr::from_ptr(name_ptr) };
        value.to_string_lossy().into_owned()
    };

    let quantization = unsafe { (api.tensor_quantization)(tensor) };

    TensorSpec {
        name,
        dims,
        ty: unsafe { (api.tensor_type)(tensor) },
        bytes: unsafe { (api.tensor_byte_size)(tensor) },
        scale: quantization.scale,
        zero_point: quantization.zero_point,
    }
}

unsafe fn release(
    tflite: &TfliteApi,
    edgetpu: Option<&EdgetpuApi>,
    model: *mut TfLiteModel,
    options: *mut TfLiteInterpreterOptions,
    interpreter: *mut TfLiteInterpreter,
    delegate: *mut TfLiteDelegate,
) {
    if !interpreter.is_null() {
        unsafe { (tflite.interpreter_delete)(interpreter) };
    }
    if !options.is_null() {
        unsafe { (tflite.options_delete)(options) };
    }
    if !model.is_null() {
        unsafe { (tflite.model_delete)(model) };
    }
    if !delegate.is_null() {
        if let Some(edgetpu) = edgetpu {
            unsafe { (edgetpu.free_delegate)(delegate) };
        }
    }
}

/// Vérifie la présence de la signature `edgetpu-custom-op` dans le modèle.
pub fn verify_edgetpu_model(path: &Path) -> Result<(), TpuError> {
    let data = std::fs::read(path)?;
    if data
        .windows(EDGETPU_SIGNATURE.len())
        .any(|window| window == EDGETPU_SIGNATURE)
    {
        Ok(())
    } else {
        Err(TpuError::ModelNotCompiled {
            path: path.to_path_buf(),
        })
    }
}

/// Session TFLite liée à un delegate Edge TPU.
///
/// Le cycle de vie est volontairement monolithique : les pointeurs sont libérés
/// dans l'ordre attendu par les deux bibliothèques C, sous peine d'utilisation
/// après libération.
pub struct Session {
    tflite: TfliteApi,
    edgetpu: Option<EdgetpuApi>,
    model: *mut TfLiteModel,
    options: *mut TfLiteInterpreterOptions,
    interpreter: *mut TfLiteInterpreter,
    delegate: *mut TfLiteDelegate,
    inputs: Vec<*mut TfLiteTensor>,
    outputs: Vec<*const TfLiteTensor>,
    input_specs: Vec<TensorSpec>,
    output_specs: Vec<TensorSpec>,
    output_buffer: Vec<u8>,
    device_type: Option<EdgetpuDeviceType>,
}

impl Session {
    /// Ouvre un modèle compilé pour l'Edge TPU avec un delegate Coral neuf.
    ///
    /// Le type de périphérique (PCIe `/dev/apex_*` ou USB) est détecté via
    /// `edgetpu_list_devices` ; PCIe reste le repli si la liste est vide.
    pub fn open(
        model_path: &Path,
        tflite_path: &Path,
        edgetpu_path: &Path,
        num_threads: i32,
    ) -> Result<Self, TpuError> {
        Self::open_with_device_type(model_path, tflite_path, edgetpu_path, num_threads, None)
    }

    /// Ouvre un modèle Edge TPU en imposant le type de périphérique
    /// (`EDGETPU_APEX_PCI` ou `EDGETPU_APEX_USB`).
    pub fn open_with_device(
        model_path: &Path,
        tflite_path: &Path,
        edgetpu_path: &Path,
        num_threads: i32,
        device_type: EdgetpuDeviceType,
    ) -> Result<Self, TpuError> {
        Self::open_with_device_type(
            model_path,
            tflite_path,
            edgetpu_path,
            num_threads,
            Some(device_type),
        )
    }

    fn open_with_device_type(
        model_path: &Path,
        tflite_path: &Path,
        edgetpu_path: &Path,
        num_threads: i32,
        requested_device: Option<EdgetpuDeviceType>,
    ) -> Result<Self, TpuError> {
        verify_edgetpu_model(model_path)?;

        let edgetpu = EdgetpuApi::load(edgetpu_path)?;
        let device_type = resolve_device_type(requested_device, edgetpu.detect_device_type());
        let delegate =
            unsafe { (edgetpu.create_delegate)(device_type, ptr::null(), ptr::null(), 0) };
        if delegate.is_null() {
            return Err(TpuError::DelegateUnavailable);
        }

        match Self::open_common(
            model_path,
            tflite_path,
            Some(&edgetpu),
            delegate,
            num_threads,
        ) {
            Ok(mut session) => {
                session.edgetpu = Some(edgetpu);
                session.device_type = Some(device_type);
                Ok(session)
            }
            Err(error) => {
                unsafe { (edgetpu.free_delegate)(delegate) };
                Err(error)
            }
        }
    }

    /// Ouvre un modèle TFLite sur le backend CPU (XNNPACK/TFLite), sans Coral.
    ///
    /// Ce chemin est réservé aux tests et au dépannage ; le delegate TPU reste
    /// le backend nominal de production.
    pub fn open_cpu(
        model_path: &Path,
        tflite_path: &Path,
        num_threads: i32,
    ) -> Result<Self, TpuError> {
        Self::open_common(model_path, tflite_path, None, ptr::null_mut(), num_threads)
    }

    fn open_common(
        model_path: &Path,
        tflite_path: &Path,
        edgetpu: Option<&EdgetpuApi>,
        delegate: *mut TfLiteDelegate,
        num_threads: i32,
    ) -> Result<Self, TpuError> {
        let tflite = TfliteApi::load(tflite_path)?;

        let cpath = CString::new(model_path.as_os_str().as_bytes())?;
        let model = unsafe { (tflite.model_create_from_file)(cpath.as_ptr()) };
        if model.is_null() {
            return Err(TpuError::TfLite {
                context: "TfLiteModelCreateFromFile",
                status: -1,
            });
        }

        let options = unsafe { (tflite.options_create)() };
        if options.is_null() {
            unsafe {
                (tflite.model_delete)(model);
            }
            return Err(TpuError::TfLite {
                context: "TfLiteInterpreterOptionsCreate",
                status: -1,
            });
        }

        unsafe {
            (tflite.options_set_num_threads)(options, num_threads);
            if !delegate.is_null() {
                (tflite.options_add_delegate)(options, delegate);
            }
        }

        let interpreter = unsafe { (tflite.interpreter_create)(model, options) };
        if interpreter.is_null() {
            unsafe {
                release(
                    &tflite,
                    edgetpu,
                    model,
                    options,
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            return Err(TpuError::TfLite {
                context: "TfLiteInterpreterCreate",
                status: -1,
            });
        }

        let status = unsafe { (tflite.allocate_tensors)(interpreter) };
        if status != TFLITE_OK {
            unsafe {
                release(
                    &tflite,
                    edgetpu,
                    model,
                    options,
                    interpreter,
                    ptr::null_mut(),
                )
            };
            return Err(TpuError::TfLite {
                context: "TfLiteInterpreterAllocateTensors",
                status,
            });
        }

        let input_count = unsafe { (tflite.input_count)(interpreter) };
        let output_count = unsafe { (tflite.output_count)(interpreter) };
        if input_count <= 0 || output_count <= 0 {
            unsafe {
                release(
                    &tflite,
                    edgetpu,
                    model,
                    options,
                    interpreter,
                    ptr::null_mut(),
                )
            };
            return Err(TpuError::TfLite {
                context: "comptage des tenseurs",
                status: -1,
            });
        }

        let mut inputs = Vec::with_capacity(input_count as usize);
        let mut input_specs = Vec::with_capacity(input_count as usize);
        for index in 0..input_count {
            let tensor = unsafe { (tflite.input_tensor)(interpreter, index) };
            if tensor.is_null() {
                unsafe {
                    release(
                        &tflite,
                        edgetpu,
                        model,
                        options,
                        interpreter,
                        ptr::null_mut(),
                    )
                };
                return Err(TpuError::NullTensor {
                    context: "TfLiteInterpreterGetInputTensor",
                    index,
                });
            }
            input_specs.push(unsafe { read_spec(&tflite, tensor) });
            inputs.push(tensor);
        }

        let mut outputs = Vec::with_capacity(output_count as usize);
        let mut output_specs = Vec::with_capacity(output_count as usize);
        for index in 0..output_count {
            let tensor = unsafe { (tflite.output_tensor)(interpreter, index) };
            if tensor.is_null() {
                unsafe {
                    release(
                        &tflite,
                        edgetpu,
                        model,
                        options,
                        interpreter,
                        ptr::null_mut(),
                    )
                };
                return Err(TpuError::NullTensor {
                    context: "TfLiteInterpreterGetOutputTensor",
                    index,
                });
            }
            output_specs.push(unsafe { read_spec(&tflite, tensor) });
            outputs.push(tensor);
        }

        let total_output = output_specs.iter().map(|spec| spec.bytes).sum();

        Ok(Self {
            tflite,
            edgetpu: None,
            model,
            options,
            interpreter,
            delegate,
            inputs,
            outputs,
            input_specs,
            output_specs,
            output_buffer: vec![0u8; total_output],
            device_type: None,
        })
    }

    pub fn input_specs(&self) -> &[TensorSpec] {
        &self.input_specs
    }

    pub fn output_specs(&self) -> &[TensorSpec] {
        &self.output_specs
    }

    pub fn edgetpu_version(&self) -> Option<String> {
        let edgetpu = self.edgetpu.as_ref()?;
        let ptr = unsafe { (edgetpu.version)() };
        if ptr.is_null() {
            None
        } else {
            let value = unsafe { CStr::from_ptr(ptr) };
            Some(value.to_string_lossy().into_owned())
        }
    }

    pub fn device_paths(&self) -> Vec<String> {
        let Some(edgetpu) = self.edgetpu.as_ref() else {
            return Vec::new();
        };
        edgetpu
            .devices()
            .into_iter()
            .map(|device| device.path)
            .filter(|path| !path.is_empty())
            .collect()
    }

    /// Type du périphérique Coral utilisé par la session (`None` en CPU).
    pub fn edgetpu_device_type(&self) -> Option<EdgetpuDeviceType> {
        self.device_type
    }

    /// Écrit les entrées, invoque, puis copie les sorties dans un tampon contigu.
    pub fn invoke(&mut self, inputs: &[&[u8]]) -> Result<(), TpuError> {
        let Self {
            tflite,
            interpreter,
            inputs: input_tensors,
            outputs: output_tensors,
            input_specs,
            output_specs,
            output_buffer,
            ..
        } = self;
        if inputs.len() != input_tensors.len() {
            return Err(TpuError::WrongInputCount {
                expected: input_tensors.len(),
                got: inputs.len(),
            });
        }

        for (index, (tensor, data)) in input_tensors.iter().zip(inputs.iter()).enumerate() {
            let expected = input_specs[index].bytes;
            if data.len() != expected {
                return Err(TpuError::WrongInputSize {
                    index,
                    expected,
                    got: data.len(),
                });
            }
            let status = unsafe {
                (tflite.tensor_copy_from)(*tensor, data.as_ptr() as *const c_void, data.len())
            };
            if status != TFLITE_OK {
                return Err(TpuError::TfLite {
                    context: "TfLiteTensorCopyFromBuffer",
                    status,
                });
            }
        }

        let status = unsafe { (tflite.invoke)(*interpreter) };
        if status != TFLITE_OK {
            return Err(TpuError::TfLite {
                context: "TfLiteInterpreterInvoke",
                status,
            });
        }

        let mut offset = 0usize;
        for (index, tensor) in output_tensors.iter().enumerate() {
            let bytes = output_specs[index].bytes;
            let destination = &mut output_buffer[offset..offset + bytes];
            let status = unsafe {
                (tflite.tensor_copy_to)(*tensor, destination.as_mut_ptr() as *mut c_void, bytes)
            };
            if status != TFLITE_OK {
                return Err(TpuError::TfLite {
                    context: "TfLiteTensorCopyToBuffer",
                    status,
                });
            }
            offset += bytes;
        }

        Ok(())
    }

    pub fn output(&self) -> &[u8] {
        &self.output_buffer
    }

    pub fn output_segments(&self) -> Vec<(&TensorSpec, &[u8])> {
        let mut segments = Vec::with_capacity(self.output_specs.len());
        let mut offset = 0usize;
        for spec in &self.output_specs {
            segments.push((spec, &self.output_buffer[offset..offset + spec.bytes]));
            offset += spec.bytes;
        }
        segments
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            release(
                &self.tflite,
                self.edgetpu.as_ref(),
                self.model,
                self.options,
                self.interpreter,
                self.delegate,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_cache_reuses_handle_without_reopening() {
        let first = Library::open(Path::new("libc.so.6")).unwrap();
        let second = Library::open(Path::new("libc.so.6")).unwrap();
        assert!(std::ptr::eq(first, second));
        let getpid = unsafe { first.symbol::<unsafe extern "C" fn() -> i32>("getpid") }.unwrap();
        assert!(unsafe { getpid() } > 0);
    }

    #[test]
    fn device_type_resolution_prefers_explicit_then_detected_then_pcie() {
        assert_eq!(
            resolve_device_type(Some(EDGETPU_APEX_USB), Some(EDGETPU_APEX_PCI)),
            EDGETPU_APEX_USB
        );
        assert_eq!(
            resolve_device_type(None, Some(EDGETPU_APEX_USB)),
            EDGETPU_APEX_USB
        );
        assert_eq!(
            resolve_device_type(None, Some(EDGETPU_APEX_PCI)),
            EDGETPU_APEX_PCI
        );
        assert_eq!(resolve_device_type(None, None), EDGETPU_APEX_PCI);
        assert_eq!(
            resolve_device_type(Some(42), Some(EDGETPU_APEX_USB)),
            EDGETPU_APEX_USB
        );
    }
}
