import * as React from 'react';
import {
  ArrowRight,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  GripVertical,
  PackageCheck,
  PackagePlus,
  RefreshCw,
  RotateCcw,
  Save,
  SearchCheck,
  Square,
  Trash2,
  UploadCloud,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { cn, copyToClipboard, matchPackPattern } from '../../lib/utils';
import type {
  CustomPackManifestItem,
  CustomPackRef,
  PackItem,
  PackOrderCustomize,
  PackRunTiming,
  SoftwareUpdateItem,
  ToolboxItem,
} from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import { InspectorPanel } from '../../components/shell/InspectorPanel';
import {
  AlertBanner,
  Badge,
  Button,
  Checkbox,
  CollapsibleGroup,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  HelpTip,
  SearchInput,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
  Tabs,
  TabsContent,
} from '../../components/ui';

const CAT_LABELS: Record<string, string> = {
  custom: '用户导入',
  hardware: '硬件检测',
  disk: '磁盘与启动盘',
  driver: '驱动管理',
  system: '系统维护',
  network: '网络工具',
  file: '文件工具',
};
const CAT_ORDER = ['custom', 'hardware', 'disk', 'driver', 'system', 'network', 'file'];

function formatSizeMb(sizeMb: number): string {
  if (sizeMb === 0) return '< 10 KB';
  if (sizeMb < 0.1) return '< 0.1 MB';
  return `${sizeMb.toFixed(1)} MB`;
}

function getCustomPackRef(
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

function resolveCustomTiming(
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

function formatInternalPackTiming(raw?: string): string {
  const val = (raw || '').trim();
  if (val === '1') return '部署期';
  if (val === '2') return '桌面期';
  return '均可';
}

function getCustomTimingBadge(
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

function getSourceKindLabel(sourceKind?: CustomPackManifestItem['sourceKind']): string {
  if (sourceKind === 'wtdr_pack') return 'WTDR.Pack';
  if (sourceKind === 'script') return '脚本';
  if (sourceKind === 'appx') return 'UWP 包';
  return '可执行';
}

interface OrderedPackItem {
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

interface PointerDragState {
  phase: 'deploy' | 'desktop';
  key: string;
  startY: number;
  active: boolean;
  targetKey: string | null;
  insertAfter: boolean;
}

export function SoftwareStep() {
  const s = useStudio();
  const p = s.profileData;
  const packs = s.catalog?.packs.packs || [];
  const localPacks = s.catalog?.localPacks || [];
  const customManifest = s.catalog?.customPacksManifest || [];
  const tools = s.catalog?.toolbox.tools || [];
  const wtPlus = s.catalog?.windsysToolsPlus;
  const wtPlusMissing = Boolean(wtPlus && !wtPlus.installed);
  const wtPlusUrl =
    wtPlus?.downloadUrl || 'https://github.com/ReWindsys/Windsys4U/releases/latest';
  const requiredPackIdSet = React.useMemo(
    () => new Set((wtPlus?.requiredPackIds || []).map((x) => x.toLowerCase())),
    [wtPlus?.requiredPackIds]
  );
  const toolboxAvailMap = s.catalog?.toolboxAvailability;
  const getToolAvail = React.useCallback(
    (t: ToolboxItem) => toolboxAvailMap?.[t.id],
    [toolboxAvailMap]
  );
  const isToolLockedByMissingWtPlus = React.useCallback(
    (t: ToolboxItem) => {
      const av = toolboxAvailMap?.[t.id];
      return Boolean(av && !av.available && av.requiresWindsysToolsPlus);
    },
    [toolboxAvailMap]
  );

  const [selectedPackKey, setSelectedPackKey] = React.useState<string | null>(null);
  const [selectedToolId, setSelectedToolId] = React.useState<string | null>(null);
  const [pointerDrag, setPointerDrag] = React.useState<PointerDragState | null>(null);
  const pointerDragRef = React.useRef<PointerDragState | null>(null);
  const orderRowRefs = React.useRef<Map<string, HTMLLIElement>>(new Map());
  const phaseListsRef = React.useRef<{
    deploy: OrderedPackItem[];
    desktop: OrderedPackItem[];
  }>({ deploy: [], desktop: [] });
  const commitPhaseReorderRef = React.useRef<
    (phase: 'deploy' | 'desktop', nextPhaseKeys: string[]) => void
  >(() => {});
  const [tbSearch, setTbSearch] = React.useState('');
  const searchRef = React.useRef<HTMLInputElement>(null);

  const selectedPackId = selectedPackKey?.startsWith('core:') ? selectedPackKey.slice(5) : null;
  const selectedCustomId = selectedPackKey?.startsWith('custom:') ? selectedPackKey.slice(7) : null;

  React.useEffect(() => {
    if (!selectedPackKey && packs.length > 0) setSelectedPackKey(`core:${packs[0].id}`);
  }, [packs, selectedPackKey]);

  React.useEffect(() => {
    if (!selectedToolId && tools.length > 0) setSelectedToolId(tools[0].id);
  }, [selectedToolId, tools]);

  const enabledToolCount = React.useMemo(
    () =>
      tools.filter(
        (t) => !isToolLockedByMissingWtPlus(t) && Boolean(s.toolboxEnabledMap[t.id])
      ).length,
    [isToolLockedByMissingWtPlus, tools, s.toolboxEnabledMap]
  );
  const toolboxMasterEnabled = Boolean((p?.packs.windsystool as { enabled?: boolean } | undefined)?.enabled);
  const setToolboxMasterEnabled = (checked: boolean) =>
    s.mutateProfile((d) => {
      if (!d.packs.windsystool || typeof d.packs.windsystool !== 'object') d.packs.windsystool = {};
      (d.packs.windsystool as { enabled: boolean }).enabled = checked;
    });

  const filteredTools = React.useMemo(() => {
    const q = tbSearch.trim().toLowerCase();
    return tools.filter(
      (t) =>
        !q ||
        t.name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.id.toLowerCase().includes(q)
    );
  }, [tbSearch, tools]);

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (s.activeView !== 'software') return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f' && s.softwareTab === 'toolbox') {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (s.softwareTab === 'packs') {
        if (!packs.length || !selectedPackKey?.startsWith('core:')) return;
        const idx = packs.findIndex((x) => x.id === selectedPackId);
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          setSelectedPackKey(`core:${packs[Math.min(packs.length - 1, idx + 1)].id}`);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          setSelectedPackKey(`core:${packs[Math.max(0, idx <= 0 ? 0 : idx - 1)].id}`);
        } else if (e.key === ' ' && selectedPackId && p) {
          e.preventDefault();
          const pk = packs.find((x) => x.id === selectedPackId);
          if (pk) {
            const cur = Boolean((p.packs[pk.id] as { enabled?: boolean } | undefined)?.enabled);
            s.mutateProfile((d) => {
              if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
              (d.packs[pk.id] as { enabled: boolean }).enabled = !cur;
            });
          }
        }
      } else {
        if (!filteredTools.length) return;
        const idx = filteredTools.findIndex((x) => x.id === selectedToolId);
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          setSelectedToolId(filteredTools[Math.min(filteredTools.length - 1, idx + 1)].id);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          setSelectedToolId(filteredTools[Math.max(0, idx <= 0 ? 0 : idx - 1)].id);
        } else if (e.key === ' ' && selectedToolId) {
          e.preventDefault();
          const targetTool = filteredTools.find((x) => x.id === selectedToolId);
          if (targetTool && !isToolLockedByMissingWtPlus(targetTool)) {
            s.setToolboxItemEnabled(selectedToolId, !s.toolboxEnabledMap[selectedToolId]);
          }
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [filteredTools, isToolLockedByMissingWtPlus, p, packs, s, selectedPackId, selectedPackKey, selectedToolId]);

  const orderedEnabledPacks = React.useMemo<OrderedPackItem[]>(() => {
    if (!p) return [];
    const items: OrderedPackItem[] = [];
    for (const pk of packs) {
      const cfg = p.packs[pk.id] as { enabled?: boolean; mode?: string } | undefined;
      if (!cfg?.enabled) continue;
      const isVcFull = pk.id === 'vcredist' && cfg.mode === 'full_aio';
      const localHit = localPacks.find((x) =>
        matchPackPattern(x.name, pk.packFilePattern, pk.defaultPackFile)
      );
      const isDesktop =
        pk.firstDesktop ||
        (pk.id === 'chrome' &&
          (localHit?.name || pk.defaultPackFile).toLowerCase() ===
            'chrome_enterprise_x64_pack.7z');
      items.push({
        key: pk.id,
        orderKeys: [pk.id.toLowerCase()],
        isCustom: false,
        phase: isDesktop ? 'desktop' : 'deploy',
        id: pk.id,
        name: pk.name,
        phaseLabel: isVcFull ? '部署+桌面' : isDesktop ? '桌面期' : '部署期',
        phaseVariant: isVcFull || isDesktop ? 'info' : 'neutral',
        defaultPos: items.length,
      });
    }
    const rawCustomList = Array.isArray(p.packs.customPacks) ? p.packs.customPacks : [];
    for (const raw of rawCustomList) {
      const file = typeof raw === 'string' ? raw.trim() : (raw.file || '').trim();
      if (!file) continue;
      const rawId = typeof raw === 'string' ? '' : (raw.id || '').trim();
      const cm = customManifest.find(
        (m) =>
          (Boolean(rawId) && m.id.toLowerCase() === rawId.toLowerCase()) ||
          m.file.toLowerCase() === file.toLowerCase()
      );
      const id = cm?.id || rawId || file;
      const canonicalKey = `custom:${cm?.id || rawId || file}`;
      const orderKeys = [canonicalKey.toLowerCase(), `custom:${file.toLowerCase()}`, file.toLowerCase()];
      const title = (typeof raw === 'object' && raw.title) || cm?.title || file;
      const timing: PackRunTiming = cm
        ? resolveCustomTiming(typeof raw === 'object' ? raw : null, cm)
        : typeof raw === 'object' &&
          (raw.runTiming === 'pack_default' || raw.runTiming === 'deploy' || raw.runTiming === 'desktop')
        ? raw.runTiming
        : typeof raw === 'object' && raw.firstDesktop
        ? 'desktop'
        : 'deploy';
      const isDesktop =
        timing === 'desktop' ||
        (timing === 'pack_default' && cm?.packMeta?.runTiming?.trim() === '2');
      const badge = getCustomTimingBadge(timing, cm?.packMeta?.runTiming);
      items.push({
        key: canonicalKey,
        orderKeys,
        isCustom: true,
        phase: isDesktop ? 'desktop' : 'deploy',
        id,
        name: title,
        phaseLabel: badge.label,
        phaseVariant: badge.variant,
        defaultPos: items.length,
      });
    }

    const orderArr = Array.isArray(p.packs.packOrder) ? p.packs.packOrder : [];
    if (orderArr.length > 0) {
      const rankMap = new Map<string, number>();
      orderArr.forEach((k, idx) => {
        const low = String(k || '').trim().toLowerCase();
        if (low && !rankMap.has(low)) rankMap.set(low, idx);
      });
      if (rankMap.size > 0) {
        items.sort((a, b) => {
          const ra = Math.min(
            ...a.orderKeys.map((k) => (rankMap.has(k) ? rankMap.get(k)! : Number.MAX_SAFE_INTEGER))
          );
          const rb = Math.min(
            ...b.orderKeys.map((k) => (rankMap.has(k) ? rankMap.get(k)! : Number.MAX_SAFE_INTEGER))
          );
          return ra !== rb ? ra - rb : a.defaultPos - b.defaultPos;
        });
      }
    }
    return items;
  }, [customManifest, localPacks, p, packs]);

  const deployOrderedPacks = React.useMemo(
    () => orderedEnabledPacks.filter((it) => it.phase === 'deploy'),
    [orderedEnabledPacks]
  );
  const desktopOrderedPacks = React.useMemo(
    () => orderedEnabledPacks.filter((it) => it.phase === 'desktop'),
    [orderedEnabledPacks]
  );
  phaseListsRef.current = {
    deploy: deployOrderedPacks,
    desktop: desktopOrderedPacks,
  };

  const packPhaseRankMap = React.useMemo(() => {
    const m = new Map<string, { phase: 'deploy' | 'desktop'; index: number; total: number }>();
    const register = (phase: 'deploy' | 'desktop', list: OrderedPackItem[]) => {
      list.forEach((it, idx) => {
        const info = { phase, index: idx + 1, total: list.length };
        m.set(it.key.toLowerCase(), info);
        it.orderKeys.forEach((k) => {
          if (!m.has(k)) m.set(k, info);
        });
      });
    };
    register('deploy', deployOrderedPacks);
    register('desktop', desktopOrderedPacks);
    return m;
  }, [deployOrderedPacks, desktopOrderedPacks]);

  const commitPhaseReorder = React.useCallback(
    (phase: 'deploy' | 'desktop', nextPhaseKeys: string[]) => {
      const deployKeys =
        phase === 'deploy'
          ? nextPhaseKeys
          : phaseListsRef.current.deploy.map((it) => it.key);
      const desktopKeys =
        phase === 'desktop'
          ? nextPhaseKeys
          : phaseListsRef.current.desktop.map((it) => it.key);
      s.mutateProfile((d) => {
        d.packs.packOrder = [...deployKeys, ...desktopKeys];
      });
    },
    [s]
  );
  commitPhaseReorderRef.current = commitPhaseReorder;

  const isDragging = Boolean(pointerDrag);
  React.useEffect(() => {
    if (!isDragging) return;
    const clearDrag = () => {
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      pointerDragRef.current = null;
      setPointerDrag(null);
    };
    const onMove = (ev: PointerEvent) => {
      const cur = pointerDragRef.current;
      if (!cur) return;
      const active = cur.active || Math.abs(ev.clientY - cur.startY) >= 4;
      if (!active) return;
      document.body.style.cursor = 'grabbing';
      document.body.style.userSelect = 'none';
      const list =
        cur.phase === 'deploy'
          ? phaseListsRef.current.deploy
          : phaseListsRef.current.desktop;
      let targetKey: string | null = null;
      let insertAfter = false;
      let firstKey: string | null = null;
      let firstTop = Number.POSITIVE_INFINITY;
      let lastKey: string | null = null;
      let lastBottom = Number.NEGATIVE_INFINITY;
      for (const item of list) {
        const el = orderRowRefs.current.get(item.key);
        if (!el) continue;
        const r = el.getBoundingClientRect();
        if (r.top < firstTop) {
          firstTop = r.top;
          firstKey = item.key;
        }
        if (r.bottom > lastBottom) {
          lastBottom = r.bottom;
          lastKey = item.key;
        }
        if (ev.clientY >= r.top && ev.clientY <= r.bottom) {
          targetKey = item.key;
          insertAfter = ev.clientY > r.top + r.height / 2;
          break;
        }
      }
      if (!targetKey) {
        if (ev.clientY < firstTop && firstKey) {
          targetKey = firstKey;
          insertAfter = false;
        } else if (ev.clientY > lastBottom && lastKey) {
          targetKey = lastKey;
          insertAfter = true;
        }
      }
      const next: PointerDragState = {
        ...cur,
        active: true,
        targetKey,
        insertAfter,
      };
      pointerDragRef.current = next;
      setPointerDrag(next);
    };
    const onUp = () => {
      const cur = pointerDragRef.current;
      if (cur && cur.active && cur.targetKey && cur.targetKey !== cur.key) {
        const list =
          cur.phase === 'deploy'
            ? phaseListsRef.current.deploy
            : phaseListsRef.current.desktop;
        const keys = list.map((it) => it.key);
        const remaining = keys.filter((k) => k !== cur.key);
        const targetIdx = remaining.indexOf(cur.targetKey);
        if (targetIdx >= 0) {
          const insertIdx = cur.insertAfter ? targetIdx + 1 : targetIdx;
          remaining.splice(insertIdx, 0, cur.key);
          const changed = remaining.some((k, i) => k !== keys[i]);
          if (changed) {
            commitPhaseReorderRef.current(cur.phase, remaining);
          }
        }
      }
      clearDrag();
    };
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') clearDrag();
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    window.addEventListener('keydown', onKey);
    return () => {
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
      window.removeEventListener('keydown', onKey);
    };
  }, [isDragging]);

  if (!p) return null;

  const movePackByKey = (orderKey: string, delta: -1 | 1) => {
    const low = orderKey.toLowerCase();
    for (const phase of ['deploy', 'desktop'] as const) {
      const list = phase === 'deploy' ? deployOrderedPacks : desktopOrderedPacks;
      const idx = list.findIndex(
        (it) => it.key.toLowerCase() === low || it.orderKeys.includes(low)
      );
      if (idx < 0) continue;
      const target = idx + delta;
      if (target < 0 || target >= list.length) return;
      const keys = list.map((it) => it.key);
      [keys[idx], keys[target]] = [keys[target], keys[idx]];
      commitPhaseReorder(phase, keys);
      return;
    }
  };

  const resetPackOrder = () => {
    s.mutateProfile((d) => {
      delete d.packs.packOrder;
    });
    s.notify('已恢复默认安装顺序', 'success');
  };

  const hasCustomOrder = Array.isArray(p.packs.packOrder) && p.packs.packOrder.length > 0;

  const toggleCustomPack = (cm: CustomPackManifestItem, checked: boolean) => {
    s.mutateProfile((d) => {
      const list = Array.isArray(d.packs.customPacks) ? [...d.packs.customPacks] : [];
      const idLow = cm.id.toLowerCase();
      const fileLow = cm.file.toLowerCase();
      const filtered = list.filter((entry) => {
        if (typeof entry === 'string') return entry.toLowerCase() !== fileLow;
        return (
          (entry.id || '').toLowerCase() !== idLow &&
          (entry.file || '').toLowerCase() !== fileLow
        );
      });
      if (checked) {
        const timing = resolveCustomTiming(null, cm);
        filtered.push({
          id: cm.id,
          file: cm.file,
          title: cm.title,
          runTiming: timing,
          firstDesktop:
            timing === 'desktop' ||
            (timing === 'pack_default' && cm.packMeta?.runTiming?.trim() === '2'),
          osUpdate: Boolean(cm.osUpdate),
        });
      }
      d.packs.customPacks = filtered;
    });
  };

  const updateCustomPackRef = (cm: CustomPackManifestItem, patch: Partial<CustomPackRef>) => {
    s.mutateProfile((d) => {
      const list = Array.isArray(d.packs.customPacks) ? [...d.packs.customPacks] : [];
      const hit = getCustomPackRef(list, cm);
      if (!hit) return;
      const merged: CustomPackRef = {
        ...hit.ref,
        id: cm.id,
        file: cm.file,
        title: cm.title,
        ...patch,
      };
      if (patch.runTiming) {
        merged.firstDesktop =
          patch.runTiming === 'desktop' ||
          (patch.runTiming === 'pack_default' && cm.packMeta?.runTiming?.trim() === '2');
      }
      list[hit.index] = merged;
      d.packs.customPacks = list;
    });
  };

  const findLocalPack = (pk: PackItem) =>
    localPacks.find((x) => matchPackPattern(x.name, pk.packFilePattern, pk.defaultPackFile));

  const findLocalFile = (fileName: string) =>
    localPacks.find((x) => x.name.toLowerCase() === fileName.toLowerCase());

  const getPackStatus = (pkId: string): SoftwareUpdateItem | undefined =>
    s.updateStatusMap[`pack:${pkId}`];

  const getToolStatus = (toolId: string): SoftwareUpdateItem | undefined =>
    s.updateStatusMap[`toolbox:${toolId}`];

  const isPackOnlineUpdatable = (pk: PackItem) =>
    pk.sourceType === 'github_release' ||
    pk.sourceType === 'direct_url' ||
    pk.sourceType === 'page_scrape';

  const isToolOnlineUpdatable = (t: ToolboxItem) =>
    !t.scrapeOnly &&
    (t.sourceType === 'github_release' ||
      t.sourceType === 'direct_url' ||
      t.sourceType === 'page_scrape');

  const isPackEnabled = (pk: PackItem) => {
    const cfg = p.packs[pk.id] as { enabled?: boolean } | undefined;
    return cfg?.enabled !== undefined ? Boolean(cfg.enabled) : Boolean(pk.defaultEnabled);
  };
  const enabledOnlinePackIds = packs
    .filter((pk) => isPackEnabled(pk) && isPackOnlineUpdatable(pk))
    .map((pk) => pk.id);
  const packsWithUpdate = packs
    .filter((pk) => isPackEnabled(pk) && getPackStatus(pk.id)?.hasUpdate)
    .map((pk) => pk.id);
  const toolsWithUpdate = tools
    .filter((t) => Boolean(s.toolboxEnabledMap[t.id]) && getToolStatus(t.id)?.hasUpdate)
    .map((t) => t.id);

  const revealLocalPack = async (fileName: string) => {
    if (!s.catalog?.repoRoot) return;
    try {
      await studioApi.revealInExplorer(`${s.catalog.repoRoot}\\assets\\packs\\${fileName}`);
    } catch (err) {
      s.notify(String(err), 'danger');
    }
  };

  const removeCustomPack = async (id: string) => {
    const targetManifest = customManifest.find((cm) => cm.id.toLowerCase() === id.toLowerCase());
    const targetFileLower = targetManifest?.file?.toLowerCase() || '';
    const targetIdLower = id.toLowerCase();
    try {
      await studioApi.removeCustomSoftware(id, 'pack', s.profileName);
      if (s.profileData) {
        const prevList = Array.isArray(s.profileData.packs.customPacks)
          ? s.profileData.packs.customPacks
          : [];
        const filtered = prevList.filter((entry) => {
          if (typeof entry === 'string') {
            const low = entry.toLowerCase();
            return low !== targetFileLower && low !== targetIdLower;
          }
          const entryId = (entry.id || '').toLowerCase();
          const entryFile = (entry.file || '').toLowerCase();
          return (
            entryId !== targetIdLower &&
            (!targetFileLower || entryFile !== targetFileLower)
          );
        });
        const prevOrder = Array.isArray(s.profileData.packs.packOrder)
          ? s.profileData.packs.packOrder
          : [];
        const filteredOrder = prevOrder.filter((k) => {
          const low = String(k || '').toLowerCase();
          return (
            low !== `custom:${targetIdLower}` &&
            (!targetFileLower || (low !== `custom:${targetFileLower}` && low !== targetFileLower))
          );
        });
        if (
          filtered.length !== prevList.length ||
          filteredOrder.length !== prevOrder.length
        ) {
          const clone = JSON.parse(JSON.stringify(s.profileData));
          clone.packs.customPacks = filtered;
          if (prevOrder.length > 0) clone.packs.packOrder = filteredOrder;
          // Non-builtin profile YAML on disk was already synced by backend; preserve existing dirty flag.
          s.replaceProfileData(clone, s.dirty);
        }
      }
      if (selectedPackKey?.toLowerCase() === `custom:${targetIdLower}`) {
        setSelectedPackKey(packs[0] ? `core:${packs[0].id}` : null);
      }
      await s.reloadCatalog();
      s.notify(`已移除自定义软件包：${id}`, 'success');
    } catch (err) {
      s.notify(`移除失败：${String(err)}`, 'danger');
    }
  };

  const removeCustomTool = async (id: string) => {
    try {
      await studioApi.removeCustomSoftware(id, 'toolbox');
      await s.reloadCatalog();
      s.notify(`已移除导入项：${id}`, 'success');
    } catch (err) {
      s.notify(`移除失败：${String(err)}`, 'danger');
    }
  };

  const saveToolboxSelection = () => s.saveToolboxSelection();

  const rebuildToolbox = async () => {
    const ok = await s.saveToolboxSelection();
    if (!ok) return;
    await s.runWorkflowTask('rebuild_toolbox', s.effectiveProxyArg);
  };

  const updateToolboxOnline = async (only?: string[]) => {
    const ok = await s.saveToolboxSelection();
    if (!ok) return;
    await s.runWorkflowTask('update_toolbox', s.effectiveProxyArg, only);
  };

  const selectedPack = selectedPackId ? packs.find((x) => x.id === selectedPackId) || null : null;
  const selectedCustomPack = selectedCustomId
    ? customManifest.find((x) => x.id.toLowerCase() === selectedCustomId.toLowerCase()) || null
    : null;
  const selectedTool = tools.find((x) => x.id === selectedToolId) || null;
  const isPacksTab = s.softwareTab === 'packs';
  const proxy = s.effectiveProxyArg;

  const renderPackBadge = (pk: PackItem, hit?: { name: string; sizeMb: number }) => {
    const st = getPackStatus(pk.id);
    if (st?.status === 'update_failed') return <Badge variant="danger">更新失败</Badge>;
    if (!hit && requiredPackIdSet.has(pk.id.toLowerCase())) {
      return (
        <Badge variant="warning" className="whitespace-nowrap">
          需 WindsysTools+
        </Badge>
      );
    }
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.status === 'check_failed') return <Badge variant="danger">检测失败</Badge>;
    if (st?.category === 'skipped' && hit) return <Badge variant="neutral">已跳过</Badge>;
    if (st?.status === 'up_to_date' && hit) return <Badge variant="success">已是最新</Badge>;
    if (hit) return <Badge variant="success" title={hit.name}>已就绪</Badge>;
    return <Badge variant="warning">未打包</Badge>;
  };

  const renderToolBadge = (t: ToolboxItem) => {
    const st = getToolStatus(t.id);
    const av = getToolAvail(t);
    const locked = Boolean(av && !av.available && av.requiresWindsysToolsPlus);
    if (st?.status === 'update_failed') return <Badge variant="danger">更新失败</Badge>;
    if (locked) {
      return (
        <Badge variant="warning" className="whitespace-nowrap">
          需 WindsysTools+
        </Badge>
      );
    }
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.status === 'check_failed') return <Badge variant="danger">检测失败</Badge>;
    if (st?.category === 'cannot_update') return <Badge variant="warning">无法自动更新</Badge>;
    if (st?.status === 'up_to_date') return <Badge variant="success">已是最新</Badge>;
    if (av && !av.available && av.onlineUpdatable) {
      return (
        <Badge variant="neutral" className="whitespace-nowrap">
          待在线下载
        </Badge>
      );
    }
    if (t.sourceType === 'user_imported') {
      return (
        <Badge variant="success">
          {t.importMode === 'manual_installer' ? '导入·手动' : '导入·便携'}
        </Badge>
      );
    }
    if (t.sourceType === 'built_in_script') return <Badge variant="info">内置脚本</Badge>;
    if (av?.sourceLocation === 'cache') {
      return (
        <Badge variant="success" className="whitespace-nowrap">
          已缓存
        </Badge>
      );
    }
    return <Badge variant="neutral">本地内置</Badge>;
  };

  return (
    <Tabs value={s.softwareTab} onValueChange={s.setSoftwareTab} className="flex h-full min-h-0 flex-col">
      <WorkspaceHeader
        title="5. 软件与工具箱"
        showInspectorToggle
        inspectorOpen={s.inspectorOpen}
        onToggleInspector={() => s.setInspectorOpen(!s.inspectorOpen)}
        centerSlot={
          <SegmentedTabsList>
            <SegmentedTabsTrigger value="packs">预装软件与运行库</SegmentedTabsTrigger>
            <SegmentedTabsTrigger value="toolbox">WindsysTool 工具箱</SegmentedTabsTrigger>
          </SegmentedTabsList>
        }
        actions={
          isPacksTab ? (
            <>
              {s.updateCenter.items.length > 0 && (
                <Button size="sm" variant="ghost" onClick={() => s.setUpdateCenterOpen(true)}>
                  更新中心
                </Button>
              )}
              {s.checkingUpdates === 'packs' || s.checkingUpdates === 'all' ? (
                <Button size="sm" variant="danger" onClick={() => s.cancelCheckUpdates()}>
                  <Square className="h-3 w-3 fill-current" />
                  中止检查
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={s.checkingUpdates !== 'none'}
                  onClick={() => s.checkUpdates('packs')}
                >
                  <SearchCheck className="h-3.5 w-3.5" />
                  检查更新
                </Button>
              )}
              <Button
                size="sm"
                variant={packsWithUpdate.length > 0 ? 'primary' : 'outline'}
                disabled={
                  Boolean(s.activeTaskId) ||
                  (packsWithUpdate.length === 0 && enabledOnlinePackIds.length === 0)
                }
                onClick={() =>
                  s.runWorkflowTask(
                    'update_packs',
                    proxy,
                    packsWithUpdate.length > 0 ? packsWithUpdate : enabledOnlinePackIds
                  )
                }
              >
                <Download className="h-3.5 w-3.5" />
                {packsWithUpdate.length > 0 ? `更新可用项 (${packsWithUpdate.length})` : '在线更新'}
              </Button>
            </>
          ) : (
            <>
              {s.updateCenter.items.length > 0 && (
                <Button size="sm" variant="ghost" onClick={() => s.setUpdateCenterOpen(true)}>
                  更新中心
                </Button>
              )}
              {s.checkingUpdates === 'toolbox' || s.checkingUpdates === 'all' ? (
                <Button size="sm" variant="danger" onClick={() => s.cancelCheckUpdates()}>
                  <Square className="h-3 w-3 fill-current" />
                  中止检查
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={s.checkingUpdates !== 'none'}
                  onClick={() => s.checkUpdates('toolbox')}
                >
                  <SearchCheck className="h-3.5 w-3.5" />
                  检查更新
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                loading={s.savingToolboxSelection}
                onClick={saveToolboxSelection}
              >
                <Save className="h-3.5 w-3.5" />
                保存勾选
              </Button>
              <Button
                size="sm"
                variant={toolsWithUpdate.length > 0 ? 'primary' : 'outline'}
                disabled={Boolean(s.activeTaskId)}
                onClick={() =>
                  updateToolboxOnline(toolsWithUpdate.length > 0 ? toolsWithUpdate : undefined)
                }
              >
                <Download className="h-3.5 w-3.5" />
                {toolsWithUpdate.length > 0
                  ? `更新可用项 (${toolsWithUpdate.length})`
                  : '在线更新'}
              </Button>
              <Button
                size="sm"
                variant="primary"
                disabled={Boolean(s.activeTaskId)}
                onClick={rebuildToolbox}
              >
                <RefreshCw className="h-3.5 w-3.5" />
                本地重打包
              </Button>
            </>
          )
        }
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {/* Sub-tab 1: WTDR.Pack core & custom silent packages */}
          <TabsContent value="packs" className="animate-view-enter flex-1 overflow-y-auto focus:outline-none">
            <div className="flex flex-col gap-2 border-b border-border bg-surface px-3.5 py-2.5">
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const f = await studioApi.pickFile('选择安装包、可执行文件或脚本', [
                      'exe',
                      'msi',
                      'cmd',
                      'bat',
                      'ps1',
                      'reg',
                      'msix',
                      'appx',
                      'appxbundle',
                      'zip',
                      '7z',
                      'pack',
                    ]);
                    if (f) await s.openImportForPath(f, 'auto');
                  }}
                >
                  <PackagePlus className="h-3.5 w-3.5" aria-hidden="true" />
                  导入可执行文件
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const f = await studioApi.pickFile('选择自定义 WTDR.Pack 软件包', [
                      '7z',
                      'pack',
                    ]);
                    if (f) await s.openImportForPath(f, 'wtdr_pack');
                  }}
                >
                  <PackageCheck className="h-3.5 w-3.5" aria-hidden="true" />
                  导入自定义 WTDR.Pack
                </Button>
                <span className="text-[12px] text-fg-muted">支持拖动操作</span>
                {packsWithUpdate.length > 0 && (
                  <Badge variant="warning" className="ml-auto">
                    检测到 {packsWithUpdate.length} 项有可用更新
                  </Badge>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-fg-secondary">
                <span>此功能由 WTDR 驱动</span>
                <button
                  type="button"
                  aria-label="什么是 WTDR？在浏览器打开 WTDR 官方文档"
                  title="https://github.com/whatk233/WTDR-Docs"
                  onClick={async () => {
                    try {
                      await studioApi.openExternalUrl('https://github.com/whatk233/WTDR-Docs');
                    } catch (err) {
                      s.notify(String(err), 'danger');
                    }
                  }}
                  className="inline-flex min-h-6 items-center gap-1 rounded-[4px] px-1 py-0.5 font-medium text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
                >
                  <span>什么是 WTDR？</span>
                  <ExternalLink className="h-3 w-3" aria-hidden="true" />
                </button>
              </div>
            </div>

            {wtPlusMissing && wtPlus && (
              <div className="px-3.5 pt-2.5">
                <AlertBanner
                  tone="warning"
                  title={
                    wtPlus.state === 'partial'
                      ? 'WindsysTools+ 离线补充包不完整'
                      : '未检测到 WindsysTools+ 离线补充包'
                  }
                  action={
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(wtPlusUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                        打开 Release 下载页
                      </Button>
                      <Button size="sm" variant="secondary" onClick={() => s.reloadCatalog()}>
                        <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                        重新检测
                      </Button>
                    </div>
                  }
                >
                  当前缺少 {wtPlus.missingPackIds.length} 个离线核心包与{' '}
                  {wtPlus.missingToolboxIds.length} 项离线工具（{wtPlus.presentCount}/
                  {wtPlus.totalCount} 就绪）。请下载 <code>WindsysTools+.zip</code> 并直接解压覆盖至工作流根目录以补全 <code>assets/</code>。
                </AlertBanner>
              </div>
            )}

            <CollapsibleGroup title="核心软件与运行库" count={packs.length} defaultOpen>
              <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                <tbody className="divide-y divide-border/70">
                  {packs.map((pk) => {
                    const cfg = (p.packs[pk.id] as { enabled?: boolean; mode?: string } | undefined) || {
                      enabled: pk.defaultEnabled,
                      mode: pk.defaultMode,
                    };
                    const hit = findLocalPack(pk);
                    const st = getPackStatus(pk.id);
                    const isSel = selectedPackKey === `core:${pk.id}`;
                    const canReplace = pk.id !== 'windsystool';
                    const rank = cfg.enabled ? packPhaseRankMap.get(pk.id.toLowerCase()) : undefined;
                    const isVcFull = pk.id === 'vcredist' && cfg.mode === 'full_aio';
                    const isDesktop =
                      pk.firstDesktop ||
                      (pk.id === 'chrome' &&
                        (hit?.name || pk.defaultPackFile).toLowerCase() ===
                          'chrome_enterprise_x64_pack.7z');
                    const phaseChip = rank
                      ? `${isVcFull ? '双段' : isDesktop ? '桌面' : '部署'} #${rank.index}`
                      : isVcFull
                      ? '部署+桌面'
                      : isDesktop
                      ? '桌面期'
                      : '部署期';
                    return (
                      <ContextMenu key={pk.id}>
                        <ContextMenuTrigger asChild>
                          <tr
                            aria-selected={isSel}
                            onClick={() => setSelectedPackKey(`core:${pk.id}`)}
                            className={cn(
                              'h-10 cursor-pointer transition-colors duration-100',
                              isSel ? 'bg-selected' : 'hover:bg-hover/55'
                            )}
                          >
                            <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                              <Checkbox
                                checked={Boolean(cfg.enabled)}
                                aria-label={`启用 ${pk.name}`}
                                onCheckedChange={(c) =>
                                  s.mutateProfile((d) => {
                                    if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
                                    (d.packs[pk.id] as { enabled: boolean }).enabled = c === true;
                                  })
                                }
                              />
                            </td>
                            <td className="min-w-[180px] px-2 font-medium text-fg">
                              <div className="flex min-w-0 items-center gap-2">
                                <span className="truncate">{pk.name}</span>
                                {pk.id === 'windsystool' && (
                                  <Badge variant="info" className="shrink-0 tabular-nums">
                                    工具箱前置开关 · 已选 {enabledToolCount} 项
                                  </Badge>
                                )}
                              </div>
                            </td>
                            <td className="w-[96px] px-2">
                              <Badge
                                variant={isDesktop || isVcFull ? 'info' : 'neutral'}
                                className="tabular-nums whitespace-nowrap"
                              >
                                {phaseChip}
                              </Badge>
                            </td>
                            <td className="hidden w-[96px] px-2 text-right font-mono text-[11px] text-fg-muted tabular-nums lg:table-cell">
                              {hit ? formatSizeMb(hit.sizeMb) : '—'}
                            </td>
                            <td className="w-[132px] pr-3.5 pl-2 text-right">
                              {renderPackBadge(pk, hit)}
                            </td>
                          </tr>
                        </ContextMenuTrigger>
                        <ContextMenuContent>
                          <ContextMenuItem
                            onSelect={() =>
                              s.mutateProfile((d) => {
                                if (!d.packs[pk.id] || typeof d.packs[pk.id] !== 'object') d.packs[pk.id] = {};
                                (d.packs[pk.id] as { enabled: boolean }).enabled = !cfg.enabled;
                              })
                            }
                          >
                            {cfg.enabled ? '禁用此软件包' : '启用此软件包'}
                          </ContextMenuItem>
                          {rank !== undefined && (
                            <>
                              <ContextMenuItem
                                disabled={rank.index <= 1}
                                onSelect={() => movePackByKey(pk.id, -1)}
                              >
                                <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                                上移安装顺序
                              </ContextMenuItem>
                              <ContextMenuItem
                                disabled={rank.index >= rank.total}
                                onSelect={() => movePackByKey(pk.id, 1)}
                              >
                                <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                                下移安装顺序
                              </ContextMenuItem>
                            </>
                          )}
                          {isPackOnlineUpdatable(pk) && (
                            <ContextMenuItem
                              disabled={Boolean(s.activeTaskId)}
                              onSelect={() => s.runWorkflowTask('update_packs', proxy, [pk.id])}
                            >
                              <Download className="h-3.5 w-3.5" aria-hidden="true" />
                              {st?.hasUpdate ? '更新至最新版' : '重新在线更新'}
                            </ContextMenuItem>
                          )}
                          {canReplace && (
                            <ContextMenuItem
                              onSelect={() => s.setReplaceTarget({ kind: 'pack', id: pk.id })}
                            >
                              <UploadCloud className="h-3.5 w-3.5" aria-hidden="true" />
                              替换安装文件…
                            </ContextMenuItem>
                          )}
                          {hit && (
                            <>
                              <ContextMenuSeparator />
                              <ContextMenuItem onSelect={() => revealLocalPack(hit.name)}>
                                <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                                在资源管理器中定位文件
                              </ContextMenuItem>
                              <ContextMenuItem
                                onSelect={async () => {
                                  await copyToClipboard(hit.name);
                                  s.notify('已复制包文件名', 'success');
                                }}
                              >
                                <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                                复制文件名
                              </ContextMenuItem>
                            </>
                          )}
                        </ContextMenuContent>
                      </ContextMenu>
                    );
                  })}
                </tbody>
              </table>
            </CollapsibleGroup>

            <CollapsibleGroup
              title="自定义软件包与可执行任务"
              count={customManifest.length}
              defaultOpen
            >
              {customManifest.length === 0 ? (
                <div className="bg-surface px-4 py-5 text-[12px] text-fg-muted">
                  暂无自定义软件包或脚本任务。可点击上方「导入可执行文件」或「导入自定义 WTDR.Pack」添加。
                </div>
              ) : (
                <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                  <tbody className="divide-y divide-border/70">
                    {customManifest.map((cm) => {
                      const entryHit = getCustomPackRef(p.packs.customPacks, cm);
                      const enabled = Boolean(entryHit);
                      const timing = resolveCustomTiming(entryHit?.ref, cm);
                      const tBadge = getCustomTimingBadge(timing, cm.packMeta?.runTiming);
                      const localHit = findLocalFile(cm.file);
                      const isSel =
                        selectedPackKey?.toLowerCase() === `custom:${cm.id.toLowerCase()}`;
                      const orderKey = `custom:${cm.id}`;
                      const rank = enabled
                        ? packPhaseRankMap.get(orderKey.toLowerCase()) ||
                          packPhaseRankMap.get(`custom:${cm.file.toLowerCase()}`)
                        : undefined;
                      const customPhaseChip = rank
                        ? `${rank.phase === 'desktop' ? '桌面' : '部署'} #${rank.index}`
                        : tBadge.label;
                      return (
                        <ContextMenu key={cm.id}>
                          <ContextMenuTrigger asChild>
                            <tr
                              aria-selected={isSel}
                              onClick={() => setSelectedPackKey(orderKey)}
                              className={cn(
                                'h-10 cursor-pointer transition-colors duration-100',
                                isSel ? 'bg-selected' : 'hover:bg-hover/55'
                              )}
                            >
                              <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                                <Checkbox
                                  checked={enabled}
                                  aria-label={`在当前方案启用 ${cm.title}`}
                                  onCheckedChange={(c) => toggleCustomPack(cm, c === true)}
                                />
                              </td>
                              <td className="min-w-[180px] px-2 font-medium text-fg">
                                <div className="flex min-w-0 items-center gap-2">
                                  <span className="truncate">{cm.title}</span>
                                  <Badge variant="neutral" className="shrink-0">
                                    {getSourceKindLabel(cm.sourceKind)}
                                  </Badge>
                                  {cm.hasVbsWarning && (
                                    <Badge variant="warning" className="shrink-0">
                                      含 VBS
                                    </Badge>
                                  )}
                                </div>
                              </td>
                              <td className="w-[96px] px-2">
                                <Badge
                                  variant={tBadge.variant}
                                  className="tabular-nums whitespace-nowrap"
                                >
                                  {customPhaseChip}
                                </Badge>
                              </td>
                              <td className="hidden w-[96px] px-2 text-right font-mono text-[11px] text-fg-muted tabular-nums lg:table-cell">
                                {localHit ? formatSizeMb(localHit.sizeMb) : '缺失'}
                              </td>
                              <td className="w-[132px] pr-3.5 pl-2 text-right">
                                <Badge variant={localHit ? 'success' : 'danger'}>
                                  {localHit ? '已就绪' : '文件缺失'}
                                </Badge>
                              </td>
                            </tr>
                          </ContextMenuTrigger>
                          <ContextMenuContent>
                            <ContextMenuItem onSelect={() => toggleCustomPack(cm, !enabled)}>
                              {enabled ? '从当前方案停用' : '在当前方案启用'}
                            </ContextMenuItem>
                            {rank !== undefined && (
                              <>
                                <ContextMenuItem
                                  disabled={rank.index <= 1}
                                  onSelect={() => movePackByKey(orderKey, -1)}
                                >
                                  <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                                  上移安装顺序
                                </ContextMenuItem>
                                <ContextMenuItem
                                  disabled={rank.index >= rank.total}
                                  onSelect={() => movePackByKey(orderKey, 1)}
                                >
                                  <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                                  下移安装顺序
                                </ContextMenuItem>
                              </>
                            )}
                            {localHit && (
                              <>
                                <ContextMenuSeparator />
                                <ContextMenuItem onSelect={() => revealLocalPack(cm.file)}>
                                  <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                                  在资源管理器中定位文件
                                </ContextMenuItem>
                                <ContextMenuItem
                                  onSelect={async () => {
                                    await copyToClipboard(cm.file);
                                    s.notify('已复制包文件名', 'success');
                                  }}
                                >
                                  <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                                  复制文件名
                                </ContextMenuItem>
                              </>
                            )}
                            <ContextMenuSeparator />
                            <ContextMenuItem danger onSelect={() => removeCustomPack(cm.id)}>
                              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                              从磁盘彻底移除
                            </ContextMenuItem>
                          </ContextMenuContent>
                        </ContextMenu>
                      );
                    })}
                  </tbody>
                </table>
              )}
            </CollapsibleGroup>

            <CollapsibleGroup
              title="安装顺序与阶段调用"
              count={orderedEnabledPacks.length}
              defaultOpen
            >
              <div className="flex flex-col bg-surface">
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-3.5 py-2 text-[11.5px] text-fg-secondary">
                  <span>按住行拖动或点击上下按钮调整同阶段顺序；部署期包全部完成后才会执行桌面期包。</span>
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    disabled={!hasCustomOrder}
                    onClick={resetPackOrder}
                  >
                    <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                    恢复默认顺序
                  </Button>
                </div>

                {(['deploy', 'desktop'] as const).map((phase) => {
                  const list = phase === 'deploy' ? deployOrderedPacks : desktopOrderedPacks;
                  const isDeploy = phase === 'deploy';
                  const stageVal = isDeploy
                    ? p.packs.deployOrderCustomize || '__default__'
                    : p.packs.desktopOrderCustomize || '__default__';
                  return (
                    <div
                      key={phase}
                      className={cn(
                        'flex flex-col',
                        !isDeploy && 'border-t border-border'
                      )}
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-subtle/60 px-3.5 py-2">
                        <div className="flex items-center gap-2">
                          <span className="text-[12px] font-semibold text-fg">
                            {isDeploy ? '阶段 1 · 系统部署期' : '阶段 2 · 首次进入桌面期'}
                          </span>
                          <Badge variant={isDeploy ? 'neutral' : 'info'} className="tabular-nums">
                            {list.length}
                          </Badge>
                        </div>
                        <label className="flex items-center gap-2 text-[11.5px] text-fg-secondary">
                          <span className="whitespace-nowrap">
                            {isDeploy ? '部署期包调用时机' : '桌面期包调用时机'}
                          </span>
                          <Select
                            value={stageVal}
                            onValueChange={(v) =>
                              s.mutateProfile((d) => {
                                if (isDeploy) {
                                  if (v === '__default__') delete d.packs.deployOrderCustomize;
                                  else d.packs.deployOrderCustomize = v as PackOrderCustomize;
                                } else {
                                  if (v === '__default__') delete d.packs.desktopOrderCustomize;
                                  else d.packs.desktopOrderCustomize = v as PackOrderCustomize;
                                }
                              })
                            }
                          >
                            <SelectTrigger className="h-7 w-[148px] bg-surface text-[11.5px]">
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value="__default__">
                                {isDeploy ? '默认 · 任务后' : '默认 · 任务前'}
                              </SelectItem>
                              <SelectItem value="BeforeTask">
                                {isDeploy ? '部署任务前调用' : '桌面任务前调用'}
                              </SelectItem>
                              <SelectItem value="AfterTask">
                                {isDeploy ? '部署任务后调用' : '桌面任务后调用'}
                              </SelectItem>
                            </SelectContent>
                          </Select>
                        </label>
                      </div>

                      {list.length === 0 ? (
                        <div className="px-4 py-4 text-[12px] text-fg-muted">
                          {isDeploy ? '当前阶段无启用软件包。' : '当前阶段无启用软件包。'}
                        </div>
                      ) : (
                        <ul
                          className="divide-y divide-border/70"
                          aria-label={isDeploy ? '系统部署期安装顺序列表' : '首次进入桌面期安装顺序列表'}
                        >
                          {list.map((item, idx) => {
                            const isDragged =
                              pointerDrag?.active && pointerDrag.key === item.key;
                            const isTarget =
                              pointerDrag?.active &&
                              pointerDrag.phase === phase &&
                              pointerDrag.targetKey === item.key &&
                              pointerDrag.key !== item.key;
                            return (
                              <li
                                key={item.key}
                                ref={(el) => {
                                  if (el) orderRowRefs.current.set(item.key, el);
                                  else orderRowRefs.current.delete(item.key);
                                }}
                                onPointerDown={(e) => {
                                  if (e.button !== 0) return;
                                  if ((e.target as HTMLElement).closest('button')) return;
                                  e.preventDefault();
                                  const initState: PointerDragState = {
                                    phase,
                                    key: item.key,
                                    startY: e.clientY,
                                    active: false,
                                    targetKey: null,
                                    insertAfter: false,
                                  };
                                  pointerDragRef.current = initState;
                                  setPointerDrag(initState);
                                }}
                                className={cn(
                                  'flex h-10 cursor-grab touch-none items-center gap-2 px-3 transition-colors select-none',
                                  isDragged
                                    ? 'bg-primary-soft/60 opacity-60'
                                    : 'hover:bg-hover/45',
                                  isTarget && !pointerDrag?.insertAfter && 'border-t-2 border-t-primary',
                                  isTarget && pointerDrag?.insertAfter && 'border-b-2 border-b-primary'
                                )}
                              >
                                <GripVertical
                                  className="h-3.5 w-3.5 shrink-0 text-fg-muted"
                                  aria-hidden="true"
                                />
                                <span className="w-7 shrink-0 font-mono text-[11px] font-semibold text-fg-muted tabular-nums">
                                  #{idx + 1}
                                </span>
                                <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-fg">
                                  {item.name}
                                </span>
                                <Badge variant="neutral" className="hidden shrink-0 sm:inline-flex">
                                  {item.isCustom ? '自定义' : '核心'}
                                </Badge>
                                <Badge variant={item.phaseVariant} className="shrink-0">
                                  {item.phaseLabel}
                                </Badge>
                                <div className="flex shrink-0 items-center gap-1">
                                  <button
                                    type="button"
                                    disabled={idx === 0}
                                    aria-label={`上移 ${item.name} 安装顺序`}
                                    onClick={() => movePackByKey(item.key, -1)}
                                    className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] border border-border bg-subtle text-fg-secondary hover:bg-hover hover:text-fg disabled:cursor-not-allowed disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
                                  >
                                    <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                                  </button>
                                  <button
                                    type="button"
                                    disabled={idx === list.length - 1}
                                    aria-label={`下移 ${item.name} 安装顺序`}
                                    onClick={() => movePackByKey(item.key, 1)}
                                    className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] border border-border bg-subtle text-fg-secondary hover:bg-hover hover:text-fg disabled:cursor-not-allowed disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
                                  >
                                    <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                                  </button>
                                </div>
                              </li>
                            );
                          })}
                        </ul>
                      )}
                    </div>
                  );
                })}
              </div>
            </CollapsibleGroup>
          </TabsContent>

          {/* Sub-tab 2: WindsysTool toolbox */}
          <TabsContent value="toolbox" className="animate-view-enter flex h-full flex-col focus:outline-none">
            <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-border bg-surface px-3.5 py-2.5">
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  size="sm"
                  variant="primary"
                  onClick={async () => {
                    const f = await studioApi.pickFile('选择软件或安装包', ['exe', 'msi', 'zip', '7z']);
                    if (f) await s.openImportForPath(f);
                  }}
                >
                  <PackagePlus className="h-3.5 w-3.5" />
                  导入文件
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const d = await studioApi.pickDirectory('选择便携工具文件夹');
                    if (d) await s.openImportForPath(d);
                  }}
                >
                  <UploadCloud className="h-3.5 w-3.5" />
                  导入文件夹
                </Button>
                <label className="ml-1 inline-flex cursor-pointer items-center gap-2 rounded-[6px] border border-border bg-subtle px-2.5 py-1 text-[12px] text-fg-secondary">
                  <Switch
                    checked={toolboxMasterEnabled}
                    onCheckedChange={(c) => setToolboxMasterEnabled(c === true)}
                    aria-label="在当前方案中启用工具箱"
                  />
                  <span>在当前方案中启用工具箱</span>
                </label>
                <HelpTip help={s.helpFor('customImportModes')} />
              </div>

              <SearchInput
                ref={searchRef}
                value={tbSearch}
                onChange={setTbSearch}
                placeholder="搜索工具名称或说明…"
                className="w-[220px]"
              />
            </div>

            {!toolboxMasterEnabled && (
              <div className="px-3.5 pt-2.5">
                <AlertBanner
                  tone="warning"
                  title="当前方案未启用工具箱"
                  action={
                    <Button size="sm" variant="primary" onClick={() => setToolboxMasterEnabled(true)}>
                      立即启用
                    </Button>
                  }
                >
                  你可以在下方自由勾选工具并点击「本地重打包」，但只有打开上方总开关后，工具箱才会被打包进本次镜像。
                </AlertBanner>
              </div>
            )}

            {wtPlusMissing && wtPlus && wtPlus.missingToolboxIds.length > 0 && (
              <div className="px-3.5 pt-2.5">
                <AlertBanner
                  tone="warning"
                  title={
                    wtPlus.state === 'partial'
                      ? '部分离线工具尚未补齐'
                      : '未检测到 WindsysTools+ 离线补充包'
                  }
                  action={
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(wtPlusUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                        打开 Release 下载页
                      </Button>
                      <Button size="sm" variant="secondary" onClick={() => s.reloadCatalog()}>
                        <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                        重新检测
                      </Button>
                    </div>
                  }
                >
                  缺失的 {wtPlus.missingToolboxIds.length} 项离线工具已置灰锁定（解压{' '}
                  <code>WindsysTools+.zip</code> 至工作流根目录或手动替换文件后恢复可选）；可在线下载的工具仍可正常勾选。
                </AlertBanner>
              </div>
            )}

            <div className="flex-1 overflow-y-auto">
              {CAT_ORDER.map((cat) => {
                const items = filteredTools.filter(
                  (t) => t.category === cat || (cat === 'custom' && !CAT_LABELS[t.category])
                );
                if (!items.length) return null;
                return (
                  <CollapsibleGroup key={cat} title={CAT_LABELS[cat] || cat} count={items.length} defaultOpen>
                    <table className="w-full table-fixed border-collapse text-left text-[12.5px]">
                      <tbody className="divide-y divide-border/70">
                        {items.map((t: ToolboxItem) => {
                          const isSel = selectedToolId === t.id;
                          const isCustom = t.sourceType === 'user_imported';
                          const locked = isToolLockedByMissingWtPlus(t);
                          const checked = !locked && Boolean(s.toolboxEnabledMap[t.id]);
                          const st = getToolStatus(t.id);
                          return (
                            <ContextMenu key={t.id}>
                              <ContextMenuTrigger asChild>
                                <tr
                                  aria-selected={isSel}
                                  onClick={() => setSelectedToolId(t.id)}
                                  className={cn(
                                    'h-9 cursor-pointer transition-colors duration-100',
                                    isSel
                                      ? 'bg-selected'
                                      : locked
                                      ? 'bg-subtle/35 hover:bg-hover/40'
                                      : 'hover:bg-hover/55'
                                  )}
                                >
                                  <td className="w-10 px-3 text-center" onClick={(e) => e.stopPropagation()}>
                                    <Checkbox
                                      checked={checked}
                                      disabled={locked}
                                      aria-label={
                                        locked
                                          ? `${t.name}，缺少 WindsysTools+，暂不可勾选`
                                          : `启用 ${t.name}`
                                      }
                                      onCheckedChange={(c) => {
                                        if (!locked) {
                                          s.setToolboxItemEnabled(t.id, c === true);
                                        }
                                      }}
                                    />
                                  </td>
                                  <td
                                    className={cn(
                                      'min-w-[160px] px-2 font-medium',
                                      locked ? 'text-fg-muted opacity-75' : 'text-fg'
                                    )}
                                  >
                                    <span className="truncate block">{t.name}</span>
                                  </td>
                                  <td
                                    className={cn(
                                      'hidden max-w-[180px] truncate px-2 font-mono text-[11px] text-fg-muted lg:table-cell',
                                      locked && 'opacity-75'
                                    )}
                                  >
                                    {t.targetExe || '—'}
                                  </td>
                                  <td className="w-[132px] pr-3.5 pl-2 text-right">
                                    {renderToolBadge(t)}
                                  </td>
                                </tr>
                              </ContextMenuTrigger>
                              <ContextMenuContent>
                                <ContextMenuItem
                                  disabled={locked}
                                  onSelect={() => {
                                    if (!locked) {
                                      s.setToolboxItemEnabled(t.id, !checked);
                                    }
                                  }}
                                >
                                  {locked
                                    ? '缺少 WindsysTools+，暂不可勾选'
                                    : checked
                                    ? '从工具箱取消勾选'
                                    : '勾选加入工具箱'}
                                </ContextMenuItem>
                                {isToolOnlineUpdatable(t) && (
                                  <ContextMenuItem
                                    disabled={Boolean(s.activeTaskId)}
                                    onSelect={() => updateToolboxOnline([t.id])}
                                  >
                                    <Download className="h-3.5 w-3.5" />
                                    {st?.hasUpdate ? '在线更新此工具' : '重新在线更新'}
                                  </ContextMenuItem>
                                )}
                                {t.sourceType !== 'built_in_script' && (
                                  <ContextMenuItem
                                    onSelect={() => s.setReplaceTarget({ kind: 'toolbox', id: t.id })}
                                  >
                                    <UploadCloud className="h-3.5 w-3.5" />
                                    手动替换文件 / 目录…
                                  </ContextMenuItem>
                                )}
                                <ContextMenuSeparator />
                                <ContextMenuItem
                                  onSelect={async () => {
                                    await copyToClipboard(t.id);
                                    s.notify(`已复制工具 ID: ${t.id}`, 'success');
                                  }}
                                >
                                  <Copy className="h-3.5 w-3.5" />
                                  复制工具 ID
                                </ContextMenuItem>
                                {t.targetExe && (
                                  <ContextMenuItem
                                    onSelect={async () => {
                                      await copyToClipboard(t.targetExe);
                                      s.notify('已复制主程序名', 'success');
                                    }}
                                  >
                                    复制主程序路径
                                  </ContextMenuItem>
                                )}
                                {isCustom && (
                                  <>
                                    <ContextMenuSeparator />
                                    <ContextMenuItem danger onSelect={() => removeCustomTool(t.id)}>
                                      <Trash2 className="h-3.5 w-3.5" />
                                      移除导入项
                                    </ContextMenuItem>
                                  </>
                                )}
                              </ContextMenuContent>
                            </ContextMenu>
                          );
                        })}
                      </tbody>
                    </table>
                  </CollapsibleGroup>
                );
              })}
            </div>
          </TabsContent>
        </div>

        {/* Right Detail Inspector */}
        <InspectorPanel
          open={s.inspectorOpen}
          title={isPacksTab ? '软件包详情' : '工具详情'}
          onClose={() => s.setInspectorOpen(false)}
        >
          {isPacksTab && selectedPack ? (
            (() => {
              const hit = findLocalPack(selectedPack);
              const st = getPackStatus(selectedPack.id);
              const cfg = (p.packs[selectedPack.id] as { enabled?: boolean; mode?: string } | undefined) || {
                enabled: selectedPack.defaultEnabled,
                mode: selectedPack.defaultMode,
              };
              const canReplace = selectedPack.id !== 'windsystool';
              const manualUrl = selectedPack.manualDownloadUrl || st?.manualDownloadUrl || '';
              return (
                <div className="flex flex-col gap-3.5">
                  <div>
                    <h3 className="text-[14px] font-semibold text-fg">{selectedPack.name}</h3>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      <Badge variant={selectedPack.firstDesktop ? 'info' : 'neutral'}>
                        {selectedPack.firstDesktop ? '首次桌面期安装' : '系统部署期安装'}
                      </Badge>
                      {renderPackBadge(selectedPack, hit)}
                    </div>
                  </div>

                  <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                    {selectedPack.description}
                  </p>

                  {!hit && requiredPackIdSet.has(selectedPack.id.toLowerCase()) && (
                    <AlertBanner tone="warning" title="需离线补充包 WindsysTools+">
                      <div className="flex flex-col gap-2">
                        <span>
                          该组件包含在 <code>WindsysTools+.zip</code> 中，请下载解压覆盖至工作流根目录，或点击下方「替换安装文件…」手动导入。
                        </span>
                        <div>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={async () => {
                              try {
                                await studioApi.openExternalUrl(wtPlusUrl);
                              } catch (err) {
                                s.notify(String(err), 'danger');
                              }
                            }}
                          >
                            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                            打开 Release 下载页
                          </Button>
                        </div>
                      </div>
                    </AlertBanner>
                  )}

                  {st?.status === 'update_failed' && (
                    <AlertBanner
                      tone="danger"
                      title="自动更新失败"
                      action={
                        canReplace ? (
                          <Button
                            size="sm"
                            variant="danger"
                            onClick={() =>
                              s.setReplaceTarget({
                                kind: 'pack',
                                id: selectedPack.id,
                                errorHint: st.error,
                              })
                            }
                          >
                            手动选择更新包
                          </Button>
                        ) : undefined
                      }
                    >
                      <div className="break-words text-[11.5px]">{st.error}</div>
                    </AlertBanner>
                  )}

                  {st?.hasUpdate && st.status !== 'update_failed' && (
                    <AlertBanner
                      tone="warning"
                      title="检测到可用更新"
                      action={
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={Boolean(s.activeTaskId)}
                          onClick={() => s.runWorkflowTask('update_packs', proxy, [selectedPack.id])}
                        >
                          立即更新
                        </Button>
                      }
                    >
                      当前：{st.localVersion || '未安装'} → 最新：{st.remoteVersion || '远端新版'}
                    </AlertBanner>
                  )}

                  {selectedPack.supportsMode && selectedPack.modes && (
                    <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3">
                      <div className="flex items-center gap-1.5 text-[12px] font-semibold text-fg">
                        <span>安装方式</span>
                        <HelpTip help={s.helpFor('vcredistMode')} />
                      </div>
                      <Select
                        value={cfg.mode || selectedPack.defaultMode}
                        onValueChange={(val) =>
                          s.mutateProfile((d) => {
                            if (!d.packs[selectedPack.id] || typeof d.packs[selectedPack.id] !== 'object') {
                              d.packs[selectedPack.id] = {};
                            }
                            (d.packs[selectedPack.id] as { mode: string }).mode = val;
                          })
                        }
                      >
                        <SelectTrigger className="bg-surface">
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          {Object.entries(selectedPack.modes).map(([k, lbl]) => (
                            <SelectItem key={k} value={k}>
                              {lbl}
                            </SelectItem>
                          ))}
                        </SelectContent>
                      </Select>
                    </div>
                  )}

                  <div className="flex flex-col gap-1.5 border-t border-border pt-3 text-[11.5px] text-fg-muted">
                    <div>
                      匹配规则：<code className="text-fg-secondary">{selectedPack.packFilePattern}</code>
                    </div>
                    <div>
                      当前文件：<code className="text-fg-secondary break-all">{hit ? hit.name : selectedPack.defaultPackFile}</code>
                    </div>
                    {st?.localVersion && (
                      <div>
                        本地版本：<code className="text-fg-secondary">{st.localVersion}</code>
                      </div>
                    )}
                    {st?.remoteVersion && (
                      <div>
                        远端版本：<code className="text-fg-secondary">{st.remoteVersion}</code>
                      </div>
                    )}
                    {hit && (
                      <div>
                        包体积：<code className="text-fg-secondary">{formatSizeMb(hit.sizeMb)}</code>
                      </div>
                    )}
                  </div>

                  <div className="flex flex-col gap-2">
                    {selectedPack.id === 'windsystool' && (
                      <div className="flex flex-col gap-2 rounded-[8px] border border-border bg-subtle p-3 text-[12px] text-fg-secondary">
                        <div>
                          此处是<strong>当前方案是否包含工具箱的总开关</strong>；具体收录哪些工具（当前已勾选{' '}
                          <strong className="text-fg tabular-nums">{enabledToolCount}</strong> 项）请在「WindsysTool 工具箱」页签定制。
                        </div>
                        <Button
                          size="sm"
                          variant="primary"
                          onClick={() => s.setSoftwareTab('toolbox')}
                        >
                          定制工具箱子项
                          <ArrowRight className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    )}
                    {canReplace && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => s.setReplaceTarget({ kind: 'pack', id: selectedPack.id })}
                      >
                        <UploadCloud className="h-3.5 w-3.5" />
                        替换安装文件…
                      </Button>
                    )}
                    {isPackOnlineUpdatable(selectedPack) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(s.activeTaskId)}
                        onClick={() => s.runWorkflowTask('update_packs', proxy, [selectedPack.id])}
                      >
                        <Download className="h-3.5 w-3.5" />
                        {st?.hasUpdate ? '在线更新至最新版' : '重新在线拉取'}
                      </Button>
                    )}
                    {manualUrl && manualUrl.startsWith('https://') && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(manualUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        打开官方手动下载页
                      </Button>
                    )}
                    {hit && (
                      <Button size="sm" variant="ghost" onClick={() => revealLocalPack(hit.name)}>
                        <FolderOpen className="h-3.5 w-3.5" />
                        在资源管理器中定位 .7z
                      </Button>
                    )}
                  </div>
                </div>
              );
            })()
          ) : isPacksTab && selectedCustomPack ? (
            (() => {
              const entryHit = getCustomPackRef(p.packs.customPacks, selectedCustomPack);
              const enabled = Boolean(entryHit);
              const timing = resolveCustomTiming(entryHit?.ref, selectedCustomPack);
              const tBadge = getCustomTimingBadge(timing, selectedCustomPack.packMeta?.runTiming);
              const localHit = findLocalFile(selectedCustomPack.file);
              const isWtdr = selectedCustomPack.sourceKind === 'wtdr_pack';
              const meta = selectedCustomPack.packMeta;
              return (
                <div className="flex flex-col gap-3.5">
                  <div>
                    <h3 className="text-[14px] font-semibold text-fg">{selectedCustomPack.title}</h3>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      <Badge variant="neutral">{getSourceKindLabel(selectedCustomPack.sourceKind)}</Badge>
                      <Badge variant={tBadge.variant}>{tBadge.label}</Badge>
                      <Badge variant={localHit ? 'success' : 'danger'}>
                        {localHit ? '已就绪' : '文件缺失'}
                      </Badge>
                    </div>
                  </div>

                  <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                    {selectedCustomPack.description}
                  </p>

                  {selectedCustomPack.hasVbsWarning && (
                    <AlertBanner tone="warning" title="包内包含 .vbs 脚本">
                      Win11 24H2 起微软已弃用 VBScript，相关任务可能无法正常执行。
                    </AlertBanner>
                  )}

                  {enabled && (
                    <div className="flex flex-col gap-2.5 rounded-[8px] border border-border bg-subtle p-3">
                      <label className="flex flex-col gap-1 text-[12px] font-semibold text-fg">
                        <span>当前方案执行时机</span>
                        <Select
                          value={timing}
                          onValueChange={(val) =>
                            updateCustomPackRef(selectedCustomPack, {
                              runTiming: val as PackRunTiming,
                            })
                          }
                        >
                          <SelectTrigger className="bg-surface">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            {isWtdr && (
                              <SelectItem value="pack_default">
                                遵循包内配置 — {formatInternalPackTiming(meta?.runTiming)}
                              </SelectItem>
                            )}
                            <SelectItem value="deploy">系统部署期 — SYSTEM 权限</SelectItem>
                            <SelectItem value="desktop">首次进入桌面期</SelectItem>
                          </SelectContent>
                        </Select>
                      </label>
                      <label className="flex min-h-6 cursor-pointer items-center gap-2 text-[12px] text-fg-secondary">
                        <Checkbox
                          checked={Boolean(entryHit?.ref.osUpdate)}
                          onCheckedChange={(c) =>
                            updateCustomPackRef(selectedCustomPack, { osUpdate: c === true })
                          }
                        />
                        大版本覆盖升级时重新应用
                      </label>
                    </div>
                  )}

                  {isWtdr && meta && (
                    <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3 text-[11.5px] text-fg-secondary">
                      <div className="font-semibold text-fg">Config.ini 摘要</div>
                      <div>包内标题：<span className="text-fg">{meta.title || '未填写'}</span></div>
                      <div>适用系统：<span className="text-fg">{meta.sys || '不限'}</span></div>
                      <div>架构限制：<span className="text-fg">{meta.arch || '不限'}</span></div>
                      <div>包内时机：<span className="text-fg">{formatInternalPackTiming(meta.runTiming)}</span></div>
                      <div>释放路径：<code className="text-fg break-all">{meta.applyPath || '系统盘根目录'}</code></div>
                      {(meta.beforeTasks.length > 0 || meta.afterTasks.length > 0) && (
                        <div className="mt-1 flex flex-col gap-0.5 border-t border-border/70 pt-1.5 font-mono text-[11px] text-fg-muted">
                          {meta.beforeTasks.slice(0, 3).map((t, i) => (
                            <div key={`b-${i}`} className="truncate">前 {i + 1}: {t}</div>
                          ))}
                          {meta.afterTasks.slice(0, 3).map((t, i) => (
                            <div key={`a-${i}`} className="truncate">后 {i + 1}: {t}</div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  <div className="flex flex-col gap-1.5 border-t border-border pt-3 text-[11.5px] text-fg-muted">
                    <div>
                      包文件：<code className="text-fg-secondary break-all">{selectedCustomPack.file}</code>
                    </div>
                    {!isWtdr && (
                      <>
                        <div>
                          主文件：<code className="text-fg-secondary break-all">{selectedCustomPack.mainFile}</code>
                        </div>
                        <div>
                          运行参数：<code className="text-fg-secondary break-all">{selectedCustomPack.silentArgs || '无'}</code>
                        </div>
                        <div>
                          选项：<span className="text-fg-secondary">
                            {selectedCustomPack.hideWindow === false ? '显示窗口' : '隐藏窗口'}
                            {selectedCustomPack.noWait ? ' · 不等待完成' : ' · 等待完成'}
                          </span>
                        </div>
                      </>
                    )}
                    {localHit && (
                      <div>
                        包体积：<code className="text-fg-secondary">{formatSizeMb(localHit.sizeMb)}</code>
                      </div>
                    )}
                  </div>

                  <div className="flex flex-col gap-2">
                    {localHit && (
                      <Button size="sm" variant="secondary" onClick={() => revealLocalPack(selectedCustomPack.file)}>
                        <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                        在资源管理器中定位文件
                      </Button>
                    )}
                    <Button size="sm" variant="danger" onClick={() => removeCustomPack(selectedCustomPack.id)}>
                      <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                      从磁盘彻底移除
                    </Button>
                  </div>
                </div>
              );
            })()
          ) : !isPacksTab && selectedTool ? (
            (() => {
              const st = getToolStatus(selectedTool.id);
              const manualUrl =
                selectedTool.manualDownloadUrl ||
                st?.manualDownloadUrl ||
                selectedTool.pageUrl ||
                selectedTool.downloadUrl ||
                '';
              return (
                <div className="flex flex-col gap-3.5">
                  <div>
                    <h3 className="text-[14px] font-semibold text-fg">{selectedTool.name}</h3>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <span className="font-mono text-[11px] text-fg-muted">{selectedTool.id}</span>
                      {renderToolBadge(selectedTool)}
                    </div>
                  </div>
                  <p className="text-[12.5px] leading-relaxed text-fg-secondary">
                    {selectedTool.description}
                  </p>

                  {isToolLockedByMissingWtPlus(selectedTool) && (
                    <AlertBanner tone="warning" title="需离线补充包 WindsysTools+">
                      <div className="flex flex-col gap-2">
                        <span>
                          本地未检测到该离线工具文件。请下载 <code>WindsysTools+.zip</code> 解压覆盖至工作流根目录，或点击下方「手动替换文件 / 目录…」补齐后即可勾选启用。
                        </span>
                        <div>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={async () => {
                              try {
                                await studioApi.openExternalUrl(wtPlusUrl);
                              } catch (err) {
                                s.notify(String(err), 'danger');
                              }
                            }}
                          >
                            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                            打开 Release 下载页
                          </Button>
                        </div>
                      </div>
                    </AlertBanner>
                  )}

                  {(() => {
                    const av = getToolAvail(selectedTool);
                    if (!av || av.available || !av.onlineUpdatable || av.requiresWindsysToolsPlus) {
                      return null;
                    }
                    return (
                      <AlertBanner tone="info" title="尚未下载缓存">
                        本地暂无缓存文件，可勾选后点击「在线更新此项」自动拉取最新便携版。
                      </AlertBanner>
                    );
                  })()}

                  {st?.status === 'update_failed' && (
                    <AlertBanner
                      tone="danger"
                      title="自动更新失败"
                      action={
                        selectedTool.sourceType !== 'built_in_script' ? (
                          <Button
                            size="sm"
                            variant="danger"
                            onClick={() =>
                              s.setReplaceTarget({
                                kind: 'toolbox',
                                id: selectedTool.id,
                                errorHint: st.error,
                              })
                            }
                          >
                            手动选择更新包
                          </Button>
                        ) : undefined
                      }
                    >
                      <div className="break-words text-[11.5px]">{st.error}</div>
                    </AlertBanner>
                  )}

                  {st?.hasUpdate && st.status !== 'update_failed' && (
                    <AlertBanner
                      tone="warning"
                      title="检测到可用更新"
                      action={
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={Boolean(s.activeTaskId)}
                          onClick={() => updateToolboxOnline([selectedTool.id])}
                        >
                          立即更新
                        </Button>
                      }
                    >
                      当前：{st.localVersion || '本地版'} → 最新：{st.remoteVersion || '远端新版'}
                    </AlertBanner>
                  )}

                  <div className="flex flex-col gap-1.5 rounded-[8px] border border-border bg-subtle p-3 text-[11.5px]">
                    <div>
                      <span className="text-fg-muted">快捷方式：</span>
                      <span className="text-fg">{selectedTool.shortcutName || selectedTool.name}</span>
                    </div>
                    <div>
                      <span className="text-fg-muted">子目录：</span>
                      <code className="text-fg-secondary">{selectedTool.targetSubDir || '—'}</code>
                    </div>
                    <div>
                      <span className="text-fg-muted">主程序：</span>
                      <code className="text-fg-secondary">{selectedTool.targetExe || '—'}</code>
                    </div>
                  </div>

                  <div className="flex flex-col gap-2">
                    {selectedTool.sourceType !== 'built_in_script' && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => s.setReplaceTarget({ kind: 'toolbox', id: selectedTool.id })}
                      >
                        <UploadCloud className="h-3.5 w-3.5" />
                        手动替换文件 / 目录…
                      </Button>
                    )}
                    {isToolOnlineUpdatable(selectedTool) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(s.activeTaskId)}
                        onClick={() => updateToolboxOnline([selectedTool.id])}
                      >
                        <Download className="h-3.5 w-3.5" />
                        在线更新此项
                      </Button>
                    )}
                    {manualUrl && manualUrl.startsWith('https://') && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={async () => {
                          try {
                            await studioApi.openExternalUrl(manualUrl);
                          } catch (err) {
                            s.notify(String(err), 'danger');
                          }
                        }}
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        打开官方页面
                      </Button>
                    )}
                    {selectedTool.sourceType === 'user_imported' && (
                      <Button size="sm" variant="danger" onClick={() => removeCustomTool(selectedTool.id)}>
                        <Trash2 className="h-3.5 w-3.5" />
                        移除导入项
                      </Button>
                    )}
                  </div>
                </div>
              );
            })()
          ) : null}
        </InspectorPanel>
      </div>
    </Tabs>
  );
}
