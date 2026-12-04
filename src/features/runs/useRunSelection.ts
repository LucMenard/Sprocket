import { create } from 'zustand'
import type { Lane } from './look'

export type RunFilter = 'all' | Lane

/**
 * Which run the Runs screen shows, and whether its details are open (else the board); the Overview sets them when a
 * run or a count is clicked there. `filter` narrows the board and the list to one lane.
 */
export const useRunSelection = create<{
  selected: string | null
  open: boolean
  filter: RunFilter
  select: (id: string | null) => void
  close: () => void
  setFilter: (filter: RunFilter) => void
  /** The start form is open, on this workflow ('' for the first) */
  starting: string | null
  start: (workflow?: string) => void
  stopStarting: () => void
}>((set) => ({
  selected: null,
  open: false,
  filter: 'all',
  select: (selected) => set({ selected, open: selected !== null, starting: null }),
  close: () => set({ open: false, starting: null }),
  setFilter: (filter) => set({ filter }),
  starting: null,
  start: (workflow = '') => set({ starting: workflow }),
  stopStarting: () => set({ starting: null }),
}))
