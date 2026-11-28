/**
 * Theme Manager - Vuexy Dark / Light (dark-first)
 * Synchronise data-bs-theme (Bootstrap 5.3 / Vuexy) et AppState.ui.theme
 */
import { appState } from './state/AppState.js';

const THEMES = {
    'dark-pro': {
        name: 'Vuexy Dark',
        bsTheme: 'dark',
        description: 'Thème sombre Vuexy (défaut)'
    },
    'light-mode': {
        name: 'Vuexy Light',
        bsTheme: 'light',
        description: 'Thème clair Vuexy'
    }
};

class ThemeManager {
    constructor() {
        this.currentTheme = this.loadTheme();
        this.themeSelector = null;
        this.quickToggleButton = null;
        this.quickToggleIcon = null;
    }

    init() {
        console.log('[ThemeManager] Initializing Vuexy theme system...');
        this.applyTheme(this.currentTheme);
        this.setupThemeSelector();
        this.setupQuickToggle();
        console.log(`[ThemeManager] Theme initialized: ${this.currentTheme}`);
    }

    loadTheme() {
        try {
            const savedTheme = appState.getStateProperty('ui.theme');
            if (savedTheme && THEMES[savedTheme]) {
                return savedTheme;
            }
        } catch (error) {
            console.error('[ThemeManager] Error loading theme from AppState:', error);
        }
        return 'dark-pro';
    }

    saveTheme(themeId) {
        try {
            const currentUI = appState.getStateProperty('ui') || {};
            appState.setState({ ui: { ...currentUI, theme: themeId } }, 'saveTheme');
        } catch (error) {
            console.error('[ThemeManager] Error saving theme to AppState:', error);
        }
    }

    applyTheme(themeId) {
        if (!THEMES[themeId]) {
            themeId = 'dark-pro';
        }

        const themeConfig = THEMES[themeId];
        document.documentElement.setAttribute('data-theme', themeId);
        document.documentElement.setAttribute('data-bs-theme', themeConfig.bsTheme);

        this.currentTheme = themeId;
        this.saveTheme(themeId);

        if (this.themeSelector) {
            this.themeSelector.value = themeId;
        }
        this.updateQuickToggleUI();

        globalThis.dispatchEvent(new CustomEvent('themeChanged', {
            detail: { theme: themeId, bsTheme: themeConfig.bsTheme, themeName: themeConfig.name }
        }));
    }

    setupThemeSelector() {
        this.themeSelector = document.getElementById('theme-selector');
        if (!this.themeSelector) {
            return;
        }

        this.themeSelector.innerHTML = '';
        Object.entries(THEMES).forEach(([id, theme]) => {
            const option = document.createElement('option');
            option.value = id;
            option.textContent = theme.name;
            option.title = theme.description;
            this.themeSelector.appendChild(option);
        });

        this.themeSelector.value = this.currentTheme;
        this.themeSelector.addEventListener('change', (e) => {
            this.applyTheme(e.target.value);
        });
    }

    setupQuickToggle() {
        this.quickToggleButton = document.getElementById('theme-quick-toggle');
        this.quickToggleIcon = document.getElementById('theme-quick-icon');
        if (!this.quickToggleButton) return;

        this.updateQuickToggleUI();
        this.quickToggleButton.addEventListener('click', () => {
            const nextTheme = this.currentTheme === 'dark-pro' ? 'light-mode' : 'dark-pro';
            this.applyTheme(nextTheme);
        });
    }

    updateQuickToggleUI() {
        if (!this.quickToggleButton) return;
        const isDark = this.currentTheme === 'dark-pro';
        const label = isDark ? 'Passer au thème clair Vuexy' : 'Passer au thème sombre Vuexy';
        this.quickToggleButton.setAttribute('aria-label', label);
        this.quickToggleButton.setAttribute('title', label);
        this.quickToggleButton.setAttribute('aria-pressed', isDark ? 'false' : 'true');

        if (this.quickToggleIcon) {
            this.quickToggleIcon.className = isDark
                ? 'icon-base ti tabler-sun icon-20px'
                : 'icon-base ti tabler-moon icon-20px';
        }
    }

    getCurrentTheme() {
        return {
            id: this.currentTheme,
            ...THEMES[this.currentTheme]
        };
    }

    getAvailableThemes() {
        return THEMES;
    }
}

const themeManager = new ThemeManager();
export { themeManager, THEMES };
