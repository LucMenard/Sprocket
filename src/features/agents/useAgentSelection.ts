import { create } from 'zustand'

/**
 * Which agent type the Agents screen shows: `shared/<id>`, or `local/<workflow>/<id>` for one still defined in a
 * workflow file. The Overview sets it when a proposal is opened there.
 */
export const useAgentSelection = create<{ selected: string | null; select: (key: string | null) => void }>((set) => ({
  selected: null,
  select: (selected) => set({ selected }),
}))
