import { invoke } from '@tauri-apps/api/core';
import { icons } from '../icons';

interface WindsysIni {
  code: string;
  ver: string;
  buildTime: string;
  website: string;
}

interface DeployMessage {
  heyWp: boolean;
  message: string;
  wpMessage: string;
  progress: number;
}

interface MemUsage {
  totalMb: number;
  usedMb: number;
  percent: number;
}

function esc(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function formatDuration(sec: number): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export async function mountDeployingView(root: HTMLElement): Promise<void> {
  root.innerHTML = `
    <div class="deploy-shell" data-tauri-drag-region>
      <aside class="deploy-left" data-tauri-drag-region>
        <div class="stepper">
          <div class="step-item">
            <div class="step-rail">
              <div class="step-circle done" data-tauri-drag-region>${icons.check}</div>
              <div class="step-line"></div>
            </div>
            <div class="step-text">
              <div class="step-title">释放镜像</div>
              <div class="step-sub">已完成</div>
            </div>
          </div>
          <div class="step-item">
            <div class="step-rail">
              <div class="step-circle active">${icons.spinner}</div>
              <div class="step-line"></div>
            </div>
            <div class="step-text">
              <div class="step-title">系统部署</div>
              <div class="step-sub">进行中...</div>
            </div>
          </div>
          <div class="step-item">
            <div class="step-rail">
              <div class="step-circle pending">${icons.monitor}</div>
            </div>
            <div class="step-text">
              <div class="step-title">进入桌面</div>
              <div class="step-sub">等待中</div>
            </div>
          </div>
        </div>
      </aside>
      <main class="deploy-right" data-tauri-drag-region>
        <div class="deploy-warn" id="stallWarn" style="display:none;">
          系统部署已超过 30 分钟，若长时间无变化建议检查是否已格式化系统盘后重试。
        </div>
        <div class="deploy-msg" id="deployMsg">正在准备部署...</div>
        <div class="progress-track">
          <div class="progress-fill indeterminate" id="progressFill"></div>
        </div>
        <section class="stat-grid">
          <div class="stat-card">
            <div class="stat-label">Windsys 版本号</div>
            <div class="stat-value" id="verVal">未知</div>
          </div>
          <div class="stat-card">
            <div class="stat-label">当前已用时间</div>
            <div class="stat-value" id="elapsedVal">00:00</div>
          </div>
          <div class="stat-card">
            <div class="stat-label">CPU 占用率</div>
            <div class="stat-value" id="cpuVal">0%</div>
          </div>
          <div class="stat-card">
            <div class="stat-label">内存使用情况</div>
            <div class="stat-value" id="memVal">0%</div>
          </div>
        </section>
      </main>
    </div>
  `;

  invoke<WindsysIni | null>('get_windsys_ini')
    .then((ini) => {
      if (!ini) return;
      const el = root.querySelector('#verVal');
      if (el) {
        el.innerHTML = `<span>${esc(ini.code || '未知')}</span><span class="ver-pill">${esc(ini.ver || '未知')}</span>`;
      }
    })
    .catch(() => {});

  const startTs = Date.now();
  const pollStats = () => {
    const elapsed = Math.floor((Date.now() - startTs) / 1000);
    const eEl = root.querySelector('#elapsedVal');
    if (eEl) eEl.textContent = formatDuration(elapsed);
    if (elapsed >= 1800) {
      const w = root.querySelector('#stallWarn') as HTMLElement | null;
      if (w) w.style.display = 'block';
    }
    invoke<number>('get_cpu_usage')
      .then((cpu) => {
        const el = root.querySelector('#cpuVal');
        if (el) el.textContent = `${Math.round(cpu)}%`;
      })
      .catch(() => {});
    invoke<MemUsage>('get_mem_usage')
      .then((mem) => {
        const el = root.querySelector('#memVal');
        if (el) el.textContent = `${mem.percent}%`;
      })
      .catch(() => {});
  };

  const pollDeploy = () => {
    invoke<DeployMessage | null>('get_deploy_message')
      .then((dm) => {
        const msgEl = root.querySelector('#deployMsg');
        const fillEl = root.querySelector('#progressFill') as HTMLElement | null;
        if (!dm || !fillEl || !msgEl) return;
        const text = (dm.heyWp && dm.wpMessage) ? dm.wpMessage : dm.message;
        if (text) msgEl.textContent = text;
        if (dm.progress > 0) {
          fillEl.classList.remove('indeterminate');
          fillEl.style.width = `${Math.min(100, dm.progress)}%`;
        } else {
          fillEl.classList.add('indeterminate');
          fillEl.style.width = '';
        }
      })
      .catch(() => {});
  };

  pollStats();
  pollDeploy();
  window.setInterval(pollStats, 1000);
  window.setInterval(pollDeploy, 500);
}
