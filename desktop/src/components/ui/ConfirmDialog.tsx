'use client';

import { clsx } from 'clsx';
import { Trash2, AlertTriangle, type LucideIcon } from 'lucide-react';

interface ConfirmDialogProps {
  /** Modal title, e.g. "Clean selected caches?" */
  title: string;
  /** Short, human description of what will be removed. */
  message: string;
  /** Optional list of paths that will be affected. */
  paths?: string[];
  /** Optional human-readable total size, e.g. "1.2 GB". */
  totalSize?: string;
  /** Label for the confirm button. */
  confirmLabel?: string;
  /** The items go to the Trash. Otherwise the dialog says that they are gone for good. */
  toTrash?: boolean;
  /** What happens afterwards, when neither of the two fits. */
  note?: string;
  /** Set for an action that can be undone: neutral colors instead of red. */
  reversible?: boolean;
  /** Icon of the confirm button. */
  icon?: LucideIcon;
  onCancel: () => void;
  onConfirm: () => void;
}

// Native window.confirm() is a no-op inside the Tauri WKWebview, so actions that
// remove files use this in-app modal instead. It mirrors the trash-confirm modal
// used on the Applications page so the look stays consistent.
export default function ConfirmDialog({
  title,
  message,
  paths,
  totalSize,
  confirmLabel = 'Delete',
  toTrash = false,
  note,
  reversible = false,
  icon: Icon = Trash2,
  onCancel,
  onConfirm,
}: ConfirmDialogProps) {
  const size = totalSize ? ` (${totalSize})` : '';
  const fate = toTrash
    ? `The items above${size} go to the Trash. The disk space is freed once you empty it.`
    : `This permanently removes the items above${size} and cannot be undone.`;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm"
      onClick={onCancel}
    >
      <div
        className="dialog-card w-full max-w-md mx-4 rounded-2xl p-6"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-3 mb-4">
          <div className={clsx(
            'w-10 h-10 rounded-lg border flex items-center justify-center flex-shrink-0',
            reversible ? 'bg-brand-500/10 border-brand-500/20' : 'bg-danger-500/10 border-danger-500/20'
          )}>
            {reversible
              ? <Icon className="w-5 h-5 text-brand-300" />
              : <AlertTriangle className="w-5 h-5 text-danger-400" />}
          </div>
          <h2 className="text-lg font-bold text-white">{title}</h2>
        </div>

        <p className="text-sm text-slate-300">{message}</p>

        {paths && paths.length > 0 && (
          <div className="mt-3 max-h-40 overflow-y-auto custom-scrollbar rounded-lg border border-white/5 bg-black/20 p-2 space-y-0.5">
            {paths.map((p) => (
              <p key={p} className="text-xs text-slate-500 font-mono truncate" title={p}>
                {p}
              </p>
            ))}
          </div>
        )}

        <p className={clsx('text-xs mt-3', reversible || toTrash ? 'text-slate-400' : 'text-danger-300/90')}>
          {note ?? fate}
        </p>

        <div className="flex items-center justify-end gap-3 mt-6">
          <button
            onClick={onCancel}
            className="px-4 py-2 bg-white/5 hover:bg-white/10 text-white rounded-xl transition-all font-medium"
          >
            Cancel
          </button>
          <button
            onClick={onConfirm}
            className={clsx(
              'px-4 py-2 text-white rounded-xl transition-all font-medium flex items-center gap-2',
              reversible ? 'bg-brand-600 hover:bg-brand-500' : 'bg-danger-500/90 hover:bg-danger-500'
            )}
          >
            <Icon className="w-4 h-4" />
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
