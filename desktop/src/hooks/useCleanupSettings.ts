'use client';

import { useEffect, useState } from 'react';
import { getConfig, isTauri } from '@/lib/tauri';

interface CleanupSettings {
  /** Ask before anything is cleaned. */
  confirmBeforeDelete: boolean;
  /** Cleaned items go to the Trash instead of being deleted. */
  useTrash: boolean;
}

// Reads the cleanup settings so that a page can ask before it cleans and say what
// happens to the items. Until the config loads, or when it can't be read, the page
// asks and does not promise that anything can be restored.
export function useCleanupSettings(): CleanupSettings {
  const [settings, setSettings] = useState<CleanupSettings>({ confirmBeforeDelete: true, useTrash: false });

  useEffect(() => {
    if (!isTauri()) return;

    let cancelled = false;
    getConfig()
      .then(({ cleanup }) => {
        if (!cancelled) {
          setSettings({ confirmBeforeDelete: cleanup.confirm_before_delete, useTrash: cleanup.use_trash });
        }
      })
      .catch(() => {
        // Keep the safe defaults.
      });

    return () => {
      cancelled = true;
    };
  }, []);

  return settings;
}
