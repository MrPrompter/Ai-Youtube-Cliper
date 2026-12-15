import { useCallback, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface UseTauriCommandResult<TArgs extends Record<string, unknown> | undefined, TResult> {
  execute: (args?: TArgs) => Promise<TResult>;
  data: TResult | null;
  loading: boolean;
  error: string | null;
  reset: () => void;
}

/**
 * Custom React hook wrapping @tauri-apps/api/core `invoke` with loading, error, and data state.
 */
export function useTauriCommand<TResult = unknown, TArgs extends Record<string, unknown> | undefined = undefined>(
  commandName: string
): UseTauriCommandResult<TArgs, TResult> {
  const [data, setData] = useState<TResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const execute = useCallback(
    async (args?: TArgs): Promise<TResult> => {
      setLoading(true);
      setError(null);
      try {
        const result = await invoke<TResult>(commandName, args);
        setData(result);
        return result;
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        setError(msg);
        throw new Error(msg);
      } finally {
        setLoading(false);
      }
    },
    [commandName]
  );

  const reset = useCallback(() => {
    setData(null);
    setError(null);
    setLoading(false);
  }, []);

  return { execute, data, loading, error, reset };
}
