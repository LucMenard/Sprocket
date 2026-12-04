import { useQuery, useQueryClient } from '@tanstack/react-query'
import { listen } from '@tauri-apps/api/event'
import { useEffect } from 'react'
import { create } from 'zustand'
import { api, inTauri } from '@/lib/api'
import { useNav } from '@/lib/nav'
import { useRunSelection } from './useRunSelection'

/** How many finished runs the lists show: the latest 100, more each time older ones are asked for */
export const RUNS_SHOWN = 100
export const useRunLimit = create<{ limit: number; more: () => void }>((set) => ({
  limit: RUNS_SHOWN,
  more: () => set((s) => ({ limit: s.limit + RUNS_SHOWN })),
}))

/** The latest runs, and every run still going; reloaded whenever the engine says something changed. */
export function useRuns() {
  const limit = useRunLimit((s) => s.limit)
  return useQuery({ queryKey: ['runs', limit], queryFn: () => api.runs(undefined, limit), placeholderData: (previous) => previous })
}

/** Mounted once: turns the engine's "runs-changed" events into reloads. */
export function useRunsLive() {
  const queryClient = useQueryClient()
  useEffect(() => {
    if (!inTauri) return
    const unlisten = listen('runs-changed', () => {
      void queryClient.invalidateQueries({ queryKey: ['runs'] })
      void queryClient.invalidateQueries({ queryKey: ['job-messages'] })
    })
    // Tracket's "Open run": the window is already up, show that run
    const unshow = listen<string>('show-run', (event) => {
      void queryClient.invalidateQueries({ queryKey: ['runs'] })
      useRunSelection.getState().select(event.payload)
      useNav.getState().go('runs')
    })
    return () => {
      void unlisten.then((off) => off())
      void unshow.then((off) => off())
    }
  }, [queryClient])
}
