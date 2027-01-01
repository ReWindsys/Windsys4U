import * as React from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { AlertTriangle, FolderOpen, RotateCcw } from 'lucide-react';
import { studioApi } from './api/bridge';
import { StudioProvider, useStudio } from './store/studioStore';
import { getPathLeaf } from './lib/utils';
import type { NavView } from './types';
import { Sidebar } from './components/shell/Sidebar';
import { StepFooter } from './components/shell/StepFooter';
import { StatusBar } from './components/shell/StatusBar';
import { TempLogDrawer } from './components/shell/TempLogDrawer';
import { DragDropOverlay, type DragKind } from './components/shell/DragDropOverlay';
import { SaveAsDialog } from './components/dialogs/profile/SaveAsDialog';
import { RenameBranchDialog, DeleteBranchDialog } from './components/dialogs/profile/BranchDialogs';
import { UnsavedDialog } from './components/dialogs/profile/UnsavedDialog';
import { SnapshotDialog } from './components/dialogs/profile/SnapshotDialog';
import { ImportModal } from './components/dialogs/software/ImportModal';
import { ReplaceSoftwareDialog } from './components/dialogs/software/ReplaceSoftwareDialog';
import { SoftwareUpdateDialog } from './components/dialogs/software/SoftwareUpdateDialog';
import { AppUpdateDialog } from './components/dialogs/AppUpdateDialog';
import { SourceStep } from './features/source/SourceStep';
import { DeployStep } from './features/deploy/DeployStep';
import { TweaksStep } from './features/tweaks/TweaksStep';
import { AppxStep } from './features/appx/AppxStep';
import { SoftwareStep } from './features/software/SoftwareStep';
import { BuildStep } from './features/build/BuildStep';
import { TasksView } from './features/tasks/TasksView';
import { SettingsView } from './features/settings/SettingsView';
import { AlertBanner, Button, EmptyState, ToastStack, TooltipProvider } from './components/ui';

function classifyDroppedPath(pathStr: string): DragKind {
  if (!pathStr) return 'unknown';
  if (/\.(iso|wim|esd)$/i.test(pathStr)) return 'image';
  if (/\.ya?ml$/i.test(pathStr)) return 'profile';
  if (
    /\.(exe|msi|zip|7z|pack|cmd|bat|ps1|reg|msix|appx|appxbundle|vbs)$/i.test(pathStr) ||
    !/\.[a-z][a-z0-9]{0,9}$/i.test(getPathLeaf(pathStr))
  ) {
    return 'software';
  }
  return 'unknown';
}

function isValidDropForReplace(kind: 'pack' | 'toolbox', pathStr: string): boolean {
  if (!pathStr) return false;
  if (kind === 'pack') {
    return /\.(exe|msi|zip|7z|pack)$/i.test(pathStr);
  }
  // Toolbox replacement accepts files and arbitrary folders (including dotted names like Dism++10.1.1002.2);
  // only exclude clearly unrelated image/profile extensions up front.
  return !/\.(iso|wim|esd|ya?ml)$/i.test(pathStr);
}

class StudioErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null }
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { error: null };
  }

  static getDerivedStateFromError(error: Error): { error: Error } {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo): void {
    console.error('[Windsys Studio] Uncaught render error:', error, info.componentStack);
  }

  render() {
    if (this.state.error) {
      return (
        <div className="flex h-screen w-screen items-center justify-center bg-canvas p-8 text-fg">
          <div className="flex max-w-[520px] flex-col gap-3 rounded-[10px] border border-danger/40 bg-surface p-5 shadow-lg">
            <div className="flex items-center gap-2 text-[14px] font-semibold text-danger">
              <AlertTriangle className="h-4 w-4 shrink-0" />
              <span>界面渲染发生未预期错误</span>
            </div>
            <p className="text-[12.5px] leading-relaxed text-fg-secondary">
              可能是载入了字段不完整的外部 YAML 快照或配置数据异常。你可以尝试重置界面状态，或重新加载应用。
            </p>
            <pre className="max-h-[160px] overflow-auto rounded-[6px] border border-border bg-subtle p-2.5 font-mono text-[11px] text-fg-muted whitespace-pre-wrap break-all">
              {this.state.error.message || String(this.state.error)}
            </pre>
            <div className="flex items-center justify-end gap-2 pt-1">
              <Button
                size="sm"
                variant="secondary"
                onClick={() => this.setState({ error: null })}
              >
                尝试恢复视图
              </Button>
              <Button
                size="sm"
                variant="primary"
                onClick={() => window.location.reload()}
              >
                <RotateCcw className="h-3.5 w-3.5" />
                重新加载 Studio
              </Button>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

function StudioInner() {
  const s = useStudio();
  const studioRef = React.useRef(s);
  studioRef.current = s;
  const [dragState, setDragState] = React.useState<{
    kind: DragKind;
    leaf?: string;
    targetName?: string;
  }>({ kind: 'none' });

  // Global keyboard shortcuts (registered once via ref to avoid churn)
  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const cur = studioRef.current;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === 's') {
        e.preventDefault();
        if (e.shiftKey) cur.setSaveAsOpen(true);
        else cur.saveProfile();
        return;
      }
      if (mod && e.key.toLowerCase() === 'b') {
        e.preventDefault();
        cur.toggleSidebar();
        return;
      }
      if (mod && e.key.toLowerCase() === 'i') {
        e.preventDefault();
        cur.setInspectorOpen(!cur.inspectorOpen);
        return;
      }
      if (mod && e.key.toLowerCase() === 'j') {
        e.preventDefault();
        cur.setTempLogDrawerOpen(!cur.tempLogDrawerOpen);
        return;
      }
      if (mod && /^[1-6]$/.test(e.key)) {
        const order: NavView[] = ['source', 'deploy', 'tweaks', 'appx', 'software', 'build'];
        e.preventDefault();
        cur.setActiveView(order[parseInt(e.key, 10) - 1]);
        return;
      }
      if (e.key === 'Escape') {
        if (cur.tempLogDrawerOpen) {
          cur.setTempLogDrawerOpen(false);
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  // Native OS semantic drag-and-drop overlay & routing (subscribed once with disposed guard)
  React.useEffect(() => {
    if (!s.isTauri) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent(async (ev) => {
        if (disposed) return;
        const cur = studioRef.current;
        const p = ev.payload;
        if (p.type === 'enter' || p.type === 'over') {
          const first = 'paths' in p && p.paths?.length ? p.paths[0] : '';
          if (first) {
            const rep = cur.replaceTarget;
            if (rep) {
              const targetName =
                rep.kind === 'pack'
                  ? cur.catalog?.packs.packs.find((pk) => pk.id === rep.id)?.name || rep.id
                  : cur.catalog?.toolbox.tools.find((t) => t.id === rep.id)?.name || rep.id;
              const ok = isValidDropForReplace(rep.kind, first);
              setDragState({
                kind: ok ? (rep.kind === 'pack' ? 'replace_pack' : 'replace_toolbox') : 'unknown',
                leaf: getPathLeaf(first),
                targetName,
              });
            } else {
              setDragState({ kind: classifyDroppedPath(first), leaf: getPathLeaf(first) });
            }
          }
        } else if (p.type === 'leave') {
          setDragState({ kind: 'none' });
        } else if (p.type === 'drop') {
          setDragState({ kind: 'none' });
          const first = p.paths?.[0];
          if (!first) return;
          const rep = cur.replaceTarget;
          if (rep) {
            if (isValidDropForReplace(rep.kind, first)) {
              cur.setReplaceTarget({ ...rep, initialPath: first, dropNonce: Date.now() });
            } else {
              cur.notify(
                rep.kind === 'pack'
                  ? '核心包替换仅支持 .exe / .msi / .zip / .pack / WTDR .7z 文件'
                  : '不支持将该镜像或配置文件拖入工具箱替换窗口',
                'warning'
              );
            }
            return;
          }
          const kind = classifyDroppedPath(first);
          if (kind === 'image') {
            cur.setSourceImagePath(first);
            cur.setSourceScanResult(null);
            cur.setActiveView('source');
            cur.notify('已拖入源镜像，正在读取信息…');
            await cur.scanSourceImage({ path: first });
          } else if (kind === 'profile') {
            await cur.openSnapshotFile(first);
          } else if (kind === 'software') {
            await cur.openImportForPath(first);
          } else {
            cur.notify('不支持的文件类型，请拖入镜像、配置快照或安装包/文件夹', 'warning');
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [s.isTauri]);

  const renderMain = () => {
    if (!s.isTauri) {
      return (
        <div className="flex h-full items-center justify-center p-8">
          <AlertBanner tone="warning" title="非桌面原生环境：">
            请通过 <code>scripts\Launch-Studio.ps1</code> 或 <code>npm run tauri dev</code> 启动 Windsys Studio 完整桌面端。
          </AlertBanner>
        </div>
      );
    }
    if (s.loading) {
      return (
        <div className="flex h-full items-center justify-center p-8 text-[13px] text-fg-muted">
          正在初始化工作区…
        </div>
      );
    }
    if (!s.workspaceValid && s.activeView !== 'settings') {
      return (
        <div className="flex h-full items-center justify-center p-8">
          <EmptyState
            icon={<FolderOpen className="h-9 w-9" strokeWidth={1.5} />}
            title="未检测到 Windsys For You 工作区"
            description="请选择包含 Build.ps1 与 catalog/appx-catalog.yaml 的根目录。"
            action={
              <Button
                variant="primary"
                onClick={async () => {
                  const dir = await studioApi.pickDirectory('选择 Windsys For You 根目录');
                  if (dir) await s.switchWorkspace(dir);
                }}
              >
                选择工作目录…
              </Button>
            }
          />
        </div>
      );
    }

    switch (s.activeView) {
      case 'source':
        return <SourceStep />;
      case 'deploy':
        return <DeployStep />;
      case 'tweaks':
        return <TweaksStep />;
      case 'appx':
        return <AppxStep />;
      case 'software':
        return <SoftwareStep />;
      case 'build':
        return <BuildStep />;
      case 'tasks':
        return <TasksView />;
      case 'settings':
        return <SettingsView />;
    }
  };

  const isPipelineStep =
    s.activeView !== 'tasks' && s.activeView !== 'settings' && s.workspaceValid && !s.loading;

  return (
    <TooltipProvider delayDuration={250}>
      <div className="flex h-screen w-screen flex-col overflow-hidden bg-canvas text-fg">
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <Sidebar />
          <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
            <main className="min-h-0 flex-1 overflow-hidden">{renderMain()}</main>
            <TempLogDrawer />
            {isPipelineStep && <StepFooter />}
          </div>
        </div>
        <StatusBar />
      </div>

      {/* Global Overlays & Dialogs */}
      <DragDropOverlay
        kind={dragState.kind}
        leafName={dragState.leaf}
        targetName={dragState.targetName}
      />
      <SaveAsDialog />
      <RenameBranchDialog />
      <DeleteBranchDialog />
      <UnsavedDialog />
      <SnapshotDialog />
      <ImportModal />
      <ReplaceSoftwareDialog />
      <SoftwareUpdateDialog />
      <AppUpdateDialog />
      <ToastStack items={s.toasts} onDismiss={s.dismissToast} />
    </TooltipProvider>
  );
}

export function App() {
  return (
    <StudioErrorBoundary>
      <StudioProvider>
        <StudioInner />
      </StudioProvider>
    </StudioErrorBoundary>
  );
}
