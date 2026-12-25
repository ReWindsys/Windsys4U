import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { icons } from '../icons';

interface WindsysIni {
  code: string;
  ver: string;
  buildTime: string;
  website: string;
}

interface SystemInfo {
  ver: {
    distro: string;
    sku: string;
    release: string;
    verCode: string;
    ubr: number;
    arch: string;
  };
  os: {
    installDate: number | null;
    cpu: string;
    memBytes: number;
    graphics: string | null;
    graphicsMemMb: number | null;
    hostName: string;
    userName: string;
    uefi: boolean;
    virtualMachine: boolean;
    active: string;
  };
}

function esc(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '未知';
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1) return `${gb.toFixed(gb >= 10 ? 0 : 1)} GB`;
  return `${Math.round(bytes / (1024 * 1024))} MB`;
}

function formatRelative(unixSec: number): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSec);
  if (diff < 60) return '几秒前';
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  if (diff < 2592000) return `${Math.floor(diff / 86400)} 天前`;
  if (diff < 31536000) return `${Math.floor(diff / 2592000)} 个月前`;
  return `${Math.floor(diff / 31536000)} 年前`;
}

function formatExactDate(unixSec: number): string {
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}年${pad(d.getMonth() + 1)}月${pad(d.getDate())}日 - ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

const BLOOM_SVG = `<svg class="hero-bloom-svg" viewBox="0 0 440 440" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
  <defs>
    <linearGradient id="b1" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#60a5fa" stop-opacity="0.7"/>
      <stop offset="55%" stop-color="#2563eb" stop-opacity="0.5"/>
      <stop offset="100%" stop-color="#0f172a" stop-opacity="0.1"/>
    </linearGradient>
    <linearGradient id="b2" x1="100%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#38bdf8" stop-opacity="0.65"/>
      <stop offset="60%" stop-color="#4f46e5" stop-opacity="0.45"/>
      <stop offset="100%" stop-color="#1e3a8a" stop-opacity="0.05"/>
    </linearGradient>
  </defs>
  <path d="M220 34 C150 96, 86 126, 70 198 C56 262, 134 294, 220 270 C306 294, 384 262, 370 198 C354 126, 290 96, 220 34 Z" fill="url(#b1)"/>
  <path d="M220 64 C178 134, 128 158, 124 218 C122 258, 174 268, 220 232 C266 268, 318 258, 316 218 C312 158, 262 134, 220 64 Z" fill="url(#b2)"/>
  <ellipse cx="220" cy="186" rx="54" ry="72" fill="#7dd3fc" opacity="0.22"/>
</svg>`;

export async function mountAboutView(root: HTMLElement): Promise<void> {
  root.innerHTML = `
    <div class="about-shell">
      <header class="titlebar" data-tauri-drag-region>
        <div class="titlebar-title" data-tauri-drag-region>关于系统</div>
        <div class="titlebar-controls">
          <button type="button" class="win-btn" id="btnMin" aria-label="最小化">${icons.minimize}</button>
          <button type="button" class="win-btn" id="btnClose" aria-label="关闭">${icons.close}</button>
        </div>
      </header>
      <main class="about-main">
        <section class="card hero-card" id="heroSlot">
          ${BLOOM_SVG}
          <div class="hero-scrim">
            <div class="hero-title-row">
              <span class="hero-distro"><span class="skeleton dark" style="width:180px;height:30px;"></span></span>
            </div>
            <div class="hero-sub">Windsys 社区定制版本</div>
            <div class="hero-divider"></div>
            <div class="hero-stats">
              <div><div class="hero-stat-label">Windsys 版本号</div><div class="hero-stat-val"><span class="skeleton dark" style="width:96px;"></span></div></div>
              <div><div class="hero-stat-label">系统版本号</div><div class="hero-stat-val"><span class="skeleton dark" style="width:130px;"></span></div></div>
              <div><div class="hero-stat-label">系统安装时间</div><div class="hero-stat-val"><span class="skeleton dark" style="width:90px;"></span></div></div>
              <div><div class="hero-stat-label">激活</div><div class="hero-stat-val"><span class="skeleton dark" style="width:68px;"></span></div></div>
            </div>
          </div>
        </section>
        <section class="card specs-card" id="specsSlot"></section>
      </main>
    </div>
  `;

  const win = getCurrentWindow();
  root.querySelector('#btnMin')?.addEventListener('click', () => {
    win.minimize().catch(() => {});
  });
  root.querySelector('#btnClose')?.addEventListener('click', () => {
    win.close().catch(() => {});
  });

  const renderSpecs = (info: SystemInfo | null) => {
    const gpuText = info?.os.graphics
      ? `${info.os.graphics}${
          info.os.graphicsMemMb && info.os.graphicsMemMb > 0
            ? ` (${info.os.graphicsMemMb >= 1024 ? `${(info.os.graphicsMemMb / 1024).toFixed(1)} GB` : `${info.os.graphicsMemMb} MB`})`
            : ''
        }`
      : '未知';

    const rows = [
      { title: '处理器', value: info?.os.cpu || '未知', icon: icons.cpu },
      { title: '可用内存', value: info ? formatBytes(info.os.memBytes) : '未知', icon: icons.memory },
      { title: '显卡', value: gpuText, icon: icons.gpu },
      { title: '主机名', value: info?.os.hostName || '未知', icon: icons.server },
      { title: '用户名', value: info?.os.userName || '未知', icon: icons.user },
      { title: '虚拟机', value: info ? (info.os.virtualMachine ? '是' : '否') : '未知', icon: icons.box },
      { title: '引导方式', value: info ? (info.os.uefi ? 'UEFI' : 'Legacy') : '未知', icon: icons.boot },
    ];

    root.querySelector('#specsSlot')!.innerHTML = rows
      .map(
        (r) => `
      <div class="spec-row">
        <div class="spec-icon" aria-hidden="true">${r.icon}</div>
        <div class="spec-content">
          <div class="spec-title">${r.title}</div>
          <div class="spec-value" title="${info ? esc(r.value) : ''}">${
            info ? esc(r.value) : '<span class="skeleton"></span>'
          }</div>
        </div>
      </div>`
      )
      .join('');
  };

  renderSpecs(null);

  const [iniRes, infoRes] = await Promise.allSettled([
    invoke<WindsysIni | null>('get_windsys_ini'),
    invoke<SystemInfo>('get_system_info'),
  ]);

  const ini = iniRes.status === 'fulfilled' ? iniRes.value : null;
  const info = infoRes.status === 'fulfilled' ? infoRes.value : null;

  renderSpecs(info);

  const heroSlot = root.querySelector('#heroSlot')!;
  if (!ini) {
    heroSlot.className = 'card';
    heroSlot.innerHTML = `
      <div class="missing-card">
        <div>${icons.warn}</div>
        <h2>未检测到版本信息</h2>
        <p>当前系统缺少 C:\\Windows\\Windsys.ini，无法读取镜像代号与版本号。</p>
      </div>
    `;
    return;
  }

  const verText = info
    ? `${info.ver.release}${info.ver.ubr ? `.${info.ver.ubr}` : ''}${info.ver.verCode ? ` (${info.ver.verCode})` : ''} ${info.ver.arch}`
    : '未知';
  const relTime = info?.os.installDate ? formatRelative(info.os.installDate) : '未知';
  const exactTime = info?.os.installDate ? formatExactDate(info.os.installDate) : '';
  const hasSite = Boolean(ini.website && /^https?:\/\//i.test(ini.website.trim()));
  const supportsInterest =
    typeof HTMLButtonElement !== 'undefined' && 'interestForElement' in HTMLButtonElement.prototype;
  const supportsHintPopover = (() => {
    try {
      const probe = document.createElement('div') as HTMLElement & { popover?: string };
      probe.popover = 'hint';
      return probe.popover === 'hint';
    } catch {
      return false;
    }
  })();
  const popoverMode = supportsHintPopover ? 'hint' : 'auto';
  const popoverAction = supportsInterest ? 'show' : 'toggle';

  heroSlot.className = 'card hero-card';
  heroSlot.innerHTML = `
    ${BLOOM_SVG}
    <div class="hero-scrim">
      <div class="hero-title-row">
        <span class="hero-distro">${esc(info?.ver.distro || 'Windows')}</span>
        <span class="sku-tag">${esc(info?.ver.sku || '未知')}</span>
      </div>
      <div class="hero-sub">Windsys 社区定制版本</div>
      <div class="hero-divider"></div>
      <div class="hero-stats">
        <div>
          <div class="hero-stat-label">Windsys 版本号</div>
          <div class="hero-stat-val">${esc(ini.code || '未知')} (${esc(ini.ver || '未知')})</div>
        </div>
        <div>
          <div class="hero-stat-label">系统版本号</div>
          <div class="hero-stat-val" title="${esc(verText)}">${esc(verText)}</div>
        </div>
        <div>
          <div class="hero-stat-label">系统安装时间</div>
          <div class="hero-stat-val">
            ${
              exactTime
                ? `<button type="button" id="installDateTrigger" class="install-time-trigger" title="${esc(exactTime)}" aria-expanded="false" interestfor="installDateTip" popovertarget="installDateTip" popovertargetaction="${popoverAction}">${esc(relTime)}</button>
                   <div id="installDateTip" popover="${popoverMode}" class="install-tip" role="tooltip">${esc(exactTime)}</div>`
                : esc(relTime)
            }
          </div>
        </div>
        <div>
          <div class="hero-stat-label">激活</div>
          <div class="hero-stat-val">${esc(info?.os.active || '未知')}</div>
        </div>
      </div>
      ${
        hasSite
          ? `<button type="button" class="hero-btn" id="openSiteBtn">${icons.info}<span>了解项目</span></button>`
          : ''
      }
    </div>
  `;

  const tipTrigger = heroSlot.querySelector<HTMLButtonElement>('#installDateTrigger');
  const tipEl = heroSlot.querySelector<HTMLElement>('#installDateTip');
  if (tipTrigger && tipEl) {
    tipEl.addEventListener('toggle', (ev) => {
      const open = (ev as ToggleEvent).newState === 'open';
      tipTrigger.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
  }

  if (hasSite) {
    heroSlot.querySelector('#openSiteBtn')?.addEventListener('click', () => {
      invoke('open_url', { url: ini.website.trim() }).catch(() => {});
    });
  }
}
