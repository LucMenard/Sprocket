import { useQueryClient } from '@tanstack/react-query'

/** After a decision on a proposal, or a restore: the proposals, the signals they used up, and the agent type's file. */
export function useReload() {
  const queryClient = useQueryClient()
  return () => {
    void queryClient.invalidateQueries({ queryKey: ['runs'] })
    void queryClient.invalidateQueries({ queryKey: ['agents'] })
    void queryClient.invalidateQueries({ queryKey: ['workflows'] })
  }
}
