import type {
  CustomPackManifestItem,
  CustomPackRef,
  PackRunTiming,
} from '../../types';

export const CAT_LABELS: Record<string, string> = {
  custom: '用户导入',
  hardware: '硬件检测',
  disk: '磁盘与启动盘',
  driver: '驱动管理',
  system: '系统维护',
  network: '网络工具',
  file: '文件工具',
};

export const CAT_ORDER = ['custom', 'hardware', 'disk', 'driver', 'system', 'network', 'file'];

export function formatSizeMb(sizeMb: number): string {
  if (sizeMb === 0) return '< 10 KB';
  if (sizeMb < 0.1) return '< 0.1 MB';
  return `${sizeMb.toFixed(1)} MB`;
}

export function getCustomPackRef(
  list: Array<string | CustomPackRef> | undefined,
  cm: CustomPackManifestItem
): { index: number; raw: string | CustomPackRef; ref: CustomPackRef } | null {
  if (!Array.isArray(list)) return null;
  const idLow = cm.id.toLowerCase();
  const fileLow = cm.file.toLowerCase();
  const idx = list.findIndex((entry) => {
    if (typeof entry === 'string') return entry.toLowerCase() === fileLow;
    const eid = (entry.id || '').toLowerCase();
    const ef = (entry.file || '').toLowerCase();
    return (Boolean(eid) && eid === idLow) || ef === fileLow;
  });
  if (idx < 0) return null;
  const raw = list[idx];
  const ref: CustomPackRef =
    typeof raw === 'string'
      ? { id: cm.id, file: raw, title: cm.title, firstDesktop: cm.firstDesktop, osUpdate: cm.osUpdate }
      : raw;
  return { index: idx, raw, ref };
}

export function resolveCustomTiming(
  ref: CustomPackRef | null | undefined,
  cm: CustomPackManifestItem
): PackRunTiming {
  if (ref?.runTiming === 'pack_default' || ref?.runTiming === 'deploy' || ref?.runTiming === 'desktop') {
    return ref.runTiming;
  }
  if (cm.runTiming === 'pack_default' || cm.runTiming === 'deploy' || cm.runTiming === 'desktop') {
    return cm.runTiming;
  }
  if (ref?.firstDesktop === true || cm.firstDesktop) return 'desktop';
  if (cm.sourceKind === 'wtdr_pack') return 'pack_default';
  return 'deploy';
}

export function formatInternalPackTiming(raw?: string): string {
  const val = (raw || '').trim();
  if (val === '1') return '部署期';
  if (val === '2') return '桌面期';
  return '均可';
}

export function getCustomTimingBadge(
  timing: PackRunTiming,
  internalRunTiming?: string
): { label: string; variant: 'neutral' | 'info' } {
  if (timing === 'desktop') return { label: '桌面期', variant: 'info' };
  if (timing === 'deploy') return { label: '部署期', variant: 'neutral' };
  const inner = (internalRunTiming || '').trim();
  if (inner === '2') return { label: '包内桌面', variant: 'info' };
  if (inner === '1') return { label: '包内部署', variant: 'neutral' };
  return { label: '包内默认', variant: 'neutral' };
}

export function getSourceKindLabel(sourceKind?: CustomPackManifestItem['sourceKind']): string {
  if (sourceKind === 'wtdr_pack') return 'WTDR.Pack';
  if (sourceKind === 'script') return '脚本';
  if (sourceKind === 'appx') return 'UWP 包';
  return '可执行';
}

export interface OrderedPackItem {
  key: string;
  orderKeys: string[];
  isCustom: boolean;
  phase: 'deploy' | 'desktop';
  id: string;
  name: string;
  phaseLabel: string;
  phaseVariant: 'neutral' | 'info';
  defaultPos: number;
}

export interface PointerDragState {
  phase: 'deploy' | 'desktop';
  key: string;
  startY: number;
  active: boolean;
  targetKey: string | null;
  insertAfter: boolean;
}
