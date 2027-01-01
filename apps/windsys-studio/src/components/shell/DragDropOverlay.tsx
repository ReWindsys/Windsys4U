import * as React from 'react';
import { Disc3, FileCode2, PackagePlus, AlertTriangle } from 'lucide-react';
import { cn } from '../../lib/utils';

export type DragKind =
  | 'none'
  | 'image'
  | 'profile'
  | 'software'
  | 'replace_pack'
  | 'replace_toolbox'
  | 'unknown';

export function DragDropOverlay({
  kind,
  leafName,
  targetName,
}: {
  kind: DragKind;
  leafName?: string;
  targetName?: string;
}) {
  if (kind === 'none') return null;

  const meta = {
    image: {
      icon: Disc3,
      title: '松开以导入并只读扫描源镜像',
      desc: '自动跳转至「1. 源镜像与方案起点」并读取 Build、卷与 UWP 列表',
      tone: 'border-primary bg-primary-soft/90 text-primary',
    },
    profile: {
      icon: FileCode2,
      title: '松开以载入配置快照 (.yaml)',
      desc: '弹出快照摘要预览，确认后作为当前配置起点',
      tone: 'border-info bg-info-soft/90 text-info',
    },
    software: {
      icon: PackagePlus,
      title: '松开以导入或替换本地软件',
      desc: '自动识别安装包签名或 WTDR.Pack 元信息，支持原样导入、封装任务、导入工具箱或替换核心组件',
      tone: 'border-success bg-success-soft/90 text-success',
    },
    replace_pack: {
      icon: PackagePlus,
      title: `松开以填入替换安装包${targetName ? `（${targetName}）` : ''}`,
      desc: '支持 .exe / .msi / .zip / .pack / WTDR .7z，将直接填入当前替换弹窗',
      tone: 'border-primary bg-primary-soft/90 text-primary',
    },
    replace_toolbox: {
      icon: PackagePlus,
      title: `松开以填入替换工具文件或目录${targetName ? `（${targetName}）` : ''}`,
      desc: '支持便携文件夹（含带版本号点号的目录）、.exe / .msi / .bat / .cmd / .zip / .7z，将直接填入当前替换弹窗',
      tone: 'border-info bg-info-soft/90 text-info',
    },
    unknown: {
      icon: AlertTriangle,
      title: '不支持的文件类型',
      desc: '仅支持 .iso / .wim / .esd、.yaml 配置快照，以及 .pack / .7z / .zip / .exe / .msi / .cmd / .bat / .ps1 / .reg / .msix / .appx / 文件夹',
      tone: 'border-warning bg-warning-soft/90 text-warning',
    },
  }[kind];

  const Icon = meta.icon;

  return (
    <div className="animate-fade-in pointer-events-none fixed inset-0 z-[70] flex items-center justify-center bg-canvas/75 backdrop-blur-[3px]">
      <div
        className={cn(
          'flex w-[min(460px,86vw)] flex-col items-center gap-2.5 rounded-[12px] border-2 border-dashed p-8 text-center shadow-2xl',
          meta.tone
        )}
      >
        <Icon className="h-10 w-10" strokeWidth={1.6} />
        <div className="text-[15px] font-semibold text-fg">{meta.title}</div>
        <p className="text-[12.5px] text-fg-secondary">{meta.desc}</p>
        {leafName && (
          <code className="mt-1 rounded-[5px] bg-surface/80 px-2 py-0.5 text-[11.5px] text-fg">
            {leafName}
          </code>
        )}
      </div>
    </div>
  );
}
