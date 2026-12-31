import * as React from 'react';
import { useStudio } from '../../../store/studioStore';
import {
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../../ui';

export function UnsavedDialog() {
  const s = useStudio();
  const action = s.unsavedAction;
  const [busy, setBusy] = React.useState(false);

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      s.setUnsavedAction(null);
      await fn();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={Boolean(action)} onOpenChange={(o) => !o && s.setUnsavedAction(null)}>
      <DialogContent className="w-[min(460px,92vw)]">
        <DialogHeader>
          <DialogTitle>{action?.title || '存在未保存的更改'}</DialogTitle>
          <DialogDescription>{action?.description}</DialogDescription>
        </DialogHeader>
        <DialogBody>
          <p className="text-[12.5px] text-fg-secondary">
            {action?.bodyText || '请选择保存当前更改后再继续，或放弃未保存修改。'}
          </p>
        </DialogBody>
        <DialogFooter>
          <Button
            variant="secondary"
            autoFocus
            disabled={busy}
            onClick={() => s.setUnsavedAction(null)}
          >
            取消
          </Button>
          <Button
            variant="danger"
            disabled={busy}
            onClick={() => action && run(action.onDiscardProceed)}
          >
            {action?.discardLabel || '放弃更改'}
          </Button>
          {!action?.hideSave && (
            <Button
              variant="primary"
              loading={busy}
              onClick={() => action && run(action.onSaveThenProceed)}
            >
              保存并继续
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
