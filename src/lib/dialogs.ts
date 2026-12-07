import { create } from 'zustand'

export type SettingsCategory = 'general' | 'appearance' | 'notifications' | 'agents' | 'local-api' | 'updates' | 'data' | 'shortcuts' | 'about'

/** The dialogs over every screen: Settings (open at a category) and the command palette. Ctrl , and Ctrl K open them. */
export const useDialogs = create<{
  settings: SettingsCategory | null
  palette: boolean
  openSettings: (category?: SettingsCategory) => void
  closeSettings: () => void
  setPalette: (open: boolean) => void
}>((set) => ({
  settings: null,
  palette: false,
  openSettings: (category = 'appearance') => set({ settings: category, palette: false }),
  closeSettings: () => set({ settings: null }),
  setPalette: (palette) => set({ palette }),
}))
