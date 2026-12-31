import type * as React from 'react';
import {
  Globe,
  LayoutGrid,
  PackageX,
  ShieldCheck,
  Sparkles,
} from 'lucide-react';

export const GROUP_NAMES: Record<string, string> = {
  security: '安全与权限',
  win11_modern: 'Win11 24H2–26H2 现代治理',
  eea_benefits: 'EEA 权益关联项',
  performance: '性能与电源',
  privacy: '隐私与去广告',
  explorer: '资源管理器与桌面',
  taskbar: '任务栏',
  ime: '输入法',
  updates: 'Windows 更新',
};

const ENUM_OPTION_LABELS: Record<string, Record<string, string>> = {
  defender: {
    enabled: '保持开启（推荐）',
    disabled: '策略禁用',
  },
  firewall: {
    enabled: '全部开启',
    disabled_profiles: '关闭配置档（保留服务）',
  },
  smartScreen: {
    enabled: '开启筛选',
    disabled: '关闭拦截',
  },
  powerPlan: {
    auto: '智能自动（推荐）',
    ultimate: '强制卓越性能',
    balanced: '保持平衡',
  },
  taskbarAlign: {
    default: '系统默认（居中）',
    center: '居中对齐',
    left: '经典左对齐',
  },
  taskbarSearchMode: {
    iconOnly: '仅显示图标',
    hide: '完全隐藏',
    iconAndLabel: '图标和标签',
    bar: '完整搜索框',
  },
  taskbarCombine: {
    default: '系统默认（始终合并）',
    always: '始终合并并隐藏标签',
    whenFull: '任务栏已满时合并',
    never: '从不合并',
  },
};

export interface EeaBenefitItem {
  id: string;
  title: string;
  description: string;
  Icon: React.ComponentType<{ className?: string; strokeWidth?: number; 'aria-hidden'?: boolean }>;
}

export const EEA_AUTO_BENEFITS: readonly EeaBenefitItem[] = [
  {
    id: 'uninstallable',
    title: '原生卸载 Microsoft Edge 与应用商店',
    description:
      '解锁 Edge 官方系统级卸载入口并保留 WebView2，装机后亦可在系统设置中随时卸载或重装 Microsoft Store。',
    Icon: PackageX,
  },
  {
    id: 'default-browser',
    title: '默认浏览器一键关联与防劫持',
    description:
      '在默认应用中一键关联 .pdf、.svg、.mht、.xhtml、ftp、read 并支持固定任务栏；禁止推广弹窗绕过默认浏览器拉起 Edge，小组件与搜索外链均改走默认浏览器。',
    Icon: Globe,
  },
  {
    id: 'privacy-consent',
    title: '关闭跨应用自动登录与数据共享限制',
    description:
      '停用微软账户跨应用自动静默登录并启用显式同步同意；限制搜索框与小组件向 Bing 发送客户端数据，并将相关遥测事件标记为受限。',
    Icon: ShieldCheck,
  },
  {
    id: 'update-guard',
    title: '防止累计更新返潮与 Copilot 实体键改走搜索',
    description:
      '阻止 LCU 月度补丁自动重新固定 Copilot PWA，禁止 Copilot 读取前台窗口 OCR 内容，并将 Copilot 实体键默认行为切为系统搜索。',
    Icon: Sparkles,
  },
  {
    id: 'interop',
    title: '开放第三方生态与清晰区分系统组件',
    description:
      '允许第三方搜索引擎、小组件资讯流与系统共享扩展接入，在已安装的应用列表中将系统组件与普通应用分区展示。',
    Icon: LayoutGrid,
  },
];

export const preEeaTweaksCache = new Map<string, Record<string, boolean>>();

export function formatEnumOption(tweakId: string, opt: string): string {
  return ENUM_OPTION_LABELS[tweakId]?.[opt] || opt;
}
