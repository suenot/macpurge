import { AlertCircle, X } from 'lucide-react';

interface ErrorMessageProps {
  message: string;
  onDismiss?: () => void;
}

/** What went wrong with the last action, shown above the content it belongs to. */
export default function ErrorMessage({ message, onDismiss }: ErrorMessageProps) {
  return (
    <div role="alert" className="flex items-start gap-3 rounded-2xl border border-danger-500/20 bg-danger-500/10 p-4">
      <AlertCircle className="w-5 h-5 text-danger-400 flex-shrink-0" />
      <p className="flex-1 min-w-0 text-sm text-danger-300 break-words whitespace-pre-line">{message}</p>
      {onDismiss && (
        <button onClick={onDismiss} aria-label="Dismiss" className="text-danger-300 hover:text-white transition-colors">
          <X className="w-4 h-4" />
        </button>
      )}
    </div>
  );
}
