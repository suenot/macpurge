'use client';

import { useEffect } from 'react';
import { useRouter } from 'next/navigation';
import { isTauri, onTriggerScan } from '@/lib/tauri';
import { requestScan } from '@/lib/scanRequest';

/** "Quick Scan" in the tray menu: opens the Dashboard from any page and starts its scan. */
export default function TrayScan() {
  const router = useRouter();

  useEffect(() => {
    if (!isTauri()) return;
    const listening = onTriggerScan(() => {
      requestScan('/');
      router.push('/');
    });
    return () => {
      listening.then((stop) => stop());
    };
  }, [router]);

  return null;
}
