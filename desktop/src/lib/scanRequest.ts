/** Pages that can be asked to scan from elsewhere: the tray menu or another page. */
type ScanPage = '/' | '/dev';

let pending: ScanPage | null = null;
const pages = new Map<ScanPage, () => void>();

/** Start the scan of a page, now if it is open or as soon as it opens. */
export function requestScan(page: ScanPage) {
  const start = pages.get(page);
  if (start) start();
  else pending = page;
}

/** Called by a page when it opens. Returns the cleanup for its effect. */
export function onScanRequest(page: ScanPage, start: () => void): () => void {
  pages.set(page, start);
  if (pending === page) {
    pending = null;
    start();
  }
  return () => {
    if (pages.get(page) === start) pages.delete(page);
  };
}
