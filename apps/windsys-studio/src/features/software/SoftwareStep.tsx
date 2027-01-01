import * as React from 'react';
import {
  Download,
  RefreshCw,
  Save,
  SearchCheck,
  Square,
} from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import { matchPackPattern } from '../../lib/utils';
import type {
  CustomPackManifestItem,
  CustomPackRef,
  PackItem,
  PackRunTiming,
  SoftwareUpdateItem,
  ToolboxItem,
} from '../../types';
import { WorkspaceHeader } from '../../components/shell/WorkspaceHeader';
import {
  Badge,
  Button,
  SegmentedTabsList,
  SegmentedTabsTrigger,
  Tabs,
} from '../../components/ui';
import {
  getCustomPackRef,
  getCustomTimingBadge,
  resolveCustomTiming,
  type OrderedPackItem,
  type PointerDragState,
} from './softwareHelpers';
import { PacksTabPanel } from './PacksTabPanel';
import { ToolboxTabPanel } from './ToolboxTabPanel';
import { SoftwareInspectorPanel } from './SoftwareInspectorPanel';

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
    if (st?.status === 'update_failed' || st?.status === 'check_failed') {
      return (
        <span className="inline-flex shrink-0 items-center gap-1">
          {hit ? (
            <Badge variant="success" title={`本地文件可用：${hit.name}`}>
              本地可用
            </Badge>
          ) : (
            <Badge variant="warning">本地缺失</Badge>
          )}
          <Badge variant="danger" title={st.error || st.reason || ''}>
            {st.status === 'update_failed' ? '更新失败' : '检测失败'}
          </Badge>
        </span>
      );
    }
    if (!hit && requiredPackIdSet.has(pk.id.toLowerCase())) {
      return (
        <Badge variant="warning" className="whitespace-nowrap">
          需 WindsysTools+
        </Badge>
      );
    }
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.category === 'skipped' && hit) {
      return (
        <Badge variant="neutral" title={st.reason || ''}>
          {st.reason?.includes('手动替换') ? '已手动替换' : '已跳过'}
        </Badge>
      );
    }
    if (st?.status === 'up_to_date' && hit) return <Badge variant="success">已是最新</Badge>;
    if (hit) return <Badge variant="success" title={hit.name}>已就绪</Badge>;
    return <Badge variant="warning">未打包</Badge>;
  };

  const renderToolBadge = (t: ToolboxItem) => {
    const st = getToolStatus(t.id);
    const av = getToolAvail(t);
    const localOk = Boolean(av?.available || st?.localAvailable);
    const locked = Boolean(av && !av.available && av.requiresWindsysToolsPlus);
    if (st?.status === 'update_failed' || st?.status === 'check_failed') {
      return (
        <span className="inline-flex shrink-0 items-center gap-1">
          {localOk ? (
            <Badge variant="success" title="本地已有可用缓存或文件，构建不受影响">
              本地可用
            </Badge>
          ) : (
            <Badge variant="warning">本地缺失</Badge>
          )}
          <Badge variant="danger" title={st.error || st.reason || ''}>
            {st.status === 'update_failed' ? '更新失败' : '检测失败'}
          </Badge>
        </span>
      );
    }
    if (locked) {
      return (
        <Badge variant="warning" className="whitespace-nowrap">
          需 WindsysTools+
        </Badge>
      );
    }
    if (st?.hasUpdate) return <Badge variant="warning">有可用更新</Badge>;
    if (st?.category === 'skipped' && st.reason?.includes('手动替换')) {
      return (
        <Badge variant="neutral" title={st.reason}>
          已手动替换
        </Badge>
      );
    }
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
          <PacksTabPanel
            profileData={p}
            packs={packs}
            customManifest={customManifest}
            packsWithUpdate={packsWithUpdate}
            wtPlusMissing={wtPlusMissing}
            wtPlus={wtPlus}
            wtPlusUrl={wtPlusUrl}
            enabledToolCount={enabledToolCount}
            selectedPackKey={selectedPackKey}
            setSelectedPackKey={setSelectedPackKey}
            orderedEnabledPacks={orderedEnabledPacks}
            deployOrderedPacks={deployOrderedPacks}
            desktopOrderedPacks={desktopOrderedPacks}
            packPhaseRankMap={packPhaseRankMap}
            hasCustomOrder={hasCustomOrder}
            pointerDrag={pointerDrag}
            pointerDragRef={pointerDragRef}
            orderRowRefs={orderRowRefs}
            setPointerDrag={setPointerDrag}
            proxy={proxy}
            findLocalPack={findLocalPack}
            findLocalFile={findLocalFile}
            getPackStatus={getPackStatus}
            isPackOnlineUpdatable={isPackOnlineUpdatable}
            renderPackBadge={renderPackBadge}
            movePackByKey={movePackByKey}
            resetPackOrder={resetPackOrder}
            toggleCustomPack={toggleCustomPack}
            revealLocalPack={revealLocalPack}
            removeCustomPack={removeCustomPack}
          />

          <ToolboxTabPanel
            searchRef={searchRef}
            tbSearch={tbSearch}
            setTbSearch={setTbSearch}
            toolboxMasterEnabled={toolboxMasterEnabled}
            setToolboxMasterEnabled={setToolboxMasterEnabled}
            wtPlusMissing={wtPlusMissing}
            wtPlus={wtPlus}
            wtPlusUrl={wtPlusUrl}
            filteredTools={filteredTools}
            selectedToolId={selectedToolId}
            setSelectedToolId={setSelectedToolId}
            isToolLockedByMissingWtPlus={isToolLockedByMissingWtPlus}
            getToolStatus={getToolStatus}
            isToolOnlineUpdatable={isToolOnlineUpdatable}
            updateToolboxOnline={updateToolboxOnline}
            removeCustomTool={removeCustomTool}
            renderToolBadge={renderToolBadge}
          />
        </div>

        <SoftwareInspectorPanel
          profileData={p}
          isPacksTab={isPacksTab}
          selectedPack={selectedPack}
          selectedCustomPack={selectedCustomPack}
          selectedTool={selectedTool}
          requiredPackIdSet={requiredPackIdSet}
          wtPlusUrl={wtPlusUrl}
          enabledToolCount={enabledToolCount}
          proxy={proxy}
          findLocalPack={findLocalPack}
          findLocalFile={findLocalFile}
          getPackStatus={getPackStatus}
          getToolStatus={getToolStatus}
          getToolAvail={getToolAvail}
          isToolLockedByMissingWtPlus={isToolLockedByMissingWtPlus}
          isPackOnlineUpdatable={isPackOnlineUpdatable}
          isToolOnlineUpdatable={isToolOnlineUpdatable}
          renderPackBadge={renderPackBadge}
          renderToolBadge={renderToolBadge}
          revealLocalPack={revealLocalPack}
          updateCustomPackRef={updateCustomPackRef}
          removeCustomPack={removeCustomPack}
          updateToolboxOnline={updateToolboxOnline}
          removeCustomTool={removeCustomTool}
        />
      </div>
    </Tabs>
  );
}
