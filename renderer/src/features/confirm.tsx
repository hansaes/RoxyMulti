import * as React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';

// 不可撤销操作的二次确认
export function ConfirmDialog({ open, onOpenChange, title, desc, confirmText = '确定', onConfirm, loading }: {
  open: boolean; onOpenChange: (v: boolean) => void; title: string; desc: React.ReactNode; confirmText?: string; onConfirm: () => void; loading?: boolean;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-sm">
        <DialogHeader className="border-b-0 pb-0"><DialogTitle>{title}</DialogTitle><DialogDescription className="sr-only">{title}</DialogDescription></DialogHeader>
        <DialogBody className="pt-2 text-[13px] text-[#4e5969]">{desc}</DialogBody>
        <DialogFooter className="border-t-0 pt-0">
          <Button variant="outline" onClick={() => onOpenChange(false)}>取消</Button>
          <Button variant="destructive" loading={loading} onClick={onConfirm}>{confirmText}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
