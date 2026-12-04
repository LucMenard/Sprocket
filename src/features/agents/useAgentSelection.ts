import { create } from 'zustand'

/**
 * Which agent type the Agents screen shows: `shared/<id>`, or `local/<workflow>/<id>` for one still defined in a
 * workflow file; and whether it is open (else the cards of all of them). The Overview sets it when a proposal is
 * opened there.
 */
export const useAgentSelection = create<{ selected: string | null; open: boolean; select: (key: string | null) => void; close: () => void }>((set) => ({
  selected: null,
  open: false,
  select: (selected) => set({ selected, open: selected !== null }),
  close: () => set({ open: false }),
}))
