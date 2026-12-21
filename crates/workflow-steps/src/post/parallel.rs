//! Aide de parallélisme borné et déterministe pour le post-traitement.
//!
//! Les tâches médias du post (cropdetect A1, extraction des frames OCR A2)
//! sont indépendantes mais leurs résultats doivent rester dans l'ordre des
//! entrées : le JSON publié et les décisions sont contractuels.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

/// Applique `f` à chaque élément avec au plus `workers` travailleurs et
/// retourne les résultats dans l'ordre des entrées. `workers <= 1` exécute le
/// chemin séquentiel historique sans créer de thread.
pub(crate) fn parallel_map<T, R, F>(items: &[T], workers: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync + Send,
{
    if items.is_empty() {
        return Vec::new();
    }
    let workers = workers.max(1).min(items.len());
    if workers == 1 {
        return items
            .iter()
            .enumerate()
            .map(|(index, item)| f(index, item))
            .collect();
    }
    let queue = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let sender = sender.clone();
            let queue = &queue;
            let f = &f;
            scope.spawn(move || loop {
                let index = queue.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(index) else {
                    break;
                };
                let result = f(index, item);
                let _ = sender.send((index, result));
            });
        }
    });
    drop(sender);
    let mut results: Vec<(usize, R)> = receiver.iter().collect();
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_map_preserves_input_order_and_runs_every_item() {
        let items: Vec<usize> = (0..32).collect();
        let results = parallel_map(&items, 8, |index, item| {
            if index % 5 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            item * 2
        });
        assert_eq!(
            results,
            items.iter().map(|value| value * 2).collect::<Vec<_>>()
        );
    }

    #[test]
    fn parallel_map_handles_empty_and_single_worker() {
        let empty: Vec<usize> = Vec::new();
        let out: Vec<usize> = parallel_map(&empty, 4, |_, item| *item);
        assert!(out.is_empty());
        let items = vec![3, 1, 2];
        let out: Vec<usize> = parallel_map(&items, 1, |_, item| *item);
        assert_eq!(out, items);
    }
}
