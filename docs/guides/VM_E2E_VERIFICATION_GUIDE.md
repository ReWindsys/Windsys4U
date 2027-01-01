# Win11 全自动虚拟机端到端（E2E）实测验收方案

> **适用范围**：Windsys For You 重大架构重构、部署链改动、新增调优开关/软件包、新版本 Windows 11（24H2 / 25H2 / 26H2 / 27H2+）发布前验收。
> **基线实践**：提炼自 Phase 3 M2 在 Windows 11 26H2（`26300.10253`）上的真实构建与三大场景全自动验收（`Admin` 全新安装、`NewAccount` OOBE 建号、`OSUpdate` 原地升级）。

---

## 1. 方案选型与宿主机资源边界

### 1.1 为什么选用 VirtualBox CLI + 原生 Windows 工具
- **零外部插件依赖**：Agent Marketplace 无 VMware/VirtualBox 官方插件；社区 MCP 封装（如 `mcp-virtualbox`、`vmware-mcp`）仍只转发 `VBoxManage`/`vmrun`，缺少 GPT/UEFI VHD 预置、中文 OOBE 逐页核验和离线 Hive 只读审计能力。
- **免 Guest Additions 即可全流程可控**：`VBoxManage controlvm <vm> screenshotpng` 与 `keyboardputscancode` / `keyboardputstring` 在 UEFI、Deploying、OOBE、桌面与原地升级全阶段均直接可用。
- **零污染镜像本体**：直接构建动态 `.vhd` 磁盘启动，无需外部 WinPE `autounattend.xml` 覆写镜像自带的 `Windows\Panther\unattend.xml`；停机后通过 `diskpart attach vdisk readonly` 离线审计，完全不篡改待测系统状态。

### 1.2 16 GB 宿主机资源与隔离约束
- **工作目录隔离**：所有临时 Profile、构建产物、VHD、脚本、截图与日志统一放在 gitignored 的 `work/vm_verify/`，严禁修改源 ISO、受跟踪的 `profiles/*.yaml`、`runtime/` 或 `main` 分支。
- **内存与并发控制**：
  - 16 GB 总内存宿主机（空闲约 8 GB）下，单台 VM 分配 **4096 MB RAM / 4 vCPU**。
  - **严禁**镜像构建与 VM 并行，**严禁**两台 VM 同时运行。
  - 构建线程通过隔离 Profile 的 `output.threads` 显式限制（如 `10`），避免抢占宿主内存与 CPU。
- **磁盘空间预留**：建议预留 **≥ 90 GB** 可用空间（单次含 `out/` ISO+WIM 与 3 份动态 VHD 峰值约 85–90 GB；验收完按第 5 节立即清理）。

---

## 2. 标准 5 阶段全自动验收流水线

整个流程仅需 **2 次桌面 UAC 确认**（Stage 1 构建/预置 + Stage 5 只读审计），其余 VM 操作全程非提权执行。

### Stage 1：真实镜像构建与双 UEFI VHD 预置（UAC #1）
1. 基于 `profiles/pro-standard.yaml` 生成隔离配置 `work/vm_verify/m2-verify.yaml`（UTF-8 without BOM）：
   - 修改 `meta.code`（如 `VmVerify`）便于在部署界面识别。
   - 推荐验证输出组合（跳过慢速/高内存 LZMS 固实压缩，但保留 LZX WIM 优化与完整可启动 ISO）：
     ```yaml
     output:
       imageName: "Windsys_Win11_X64_Pro_${code}_${buildver}_${date(YYMMDD)}"
       iso: true
       esd: false
       wim: true
       compress: none
       threads: 10
       isoLabel: "W11_X64_${buildver}_VMV"
       optimizeWim: true
     ```
2. 提权脚本运行 `windsys-cli.exe build --profile ... --iso-path <源ISO> --output-dir work/vm_verify/out --work-dir work/vm_verify/build_work`。
3. 动态选取两个空闲盘符，用 `diskpart` 创建 **70 GB 动态 GPT VHD**（`maximum=71680 type=expandable` — 必须 ≥ 64 GB 才能通过 Win11 `setup.exe` 原地升级检查）：
   - EFI 分区 `200 MB`（FAT32, `label="System"`）
   - MSR 分区 `16 MB`
   - Windows 主分区（剩余全部空间, NTFS, `label="Windows"`）
4. 调用 `wimlib-imagex apply <wim> <1|2> <winLetter>:\`（失败回退 `DISM /Apply-Image`），再执行 `bcdboot <winLetter>:\Windows /s <efiLetter>: /f UEFI`。
5. 预启动不变量检查：
   - `bootmgfw.efi`、`Windows\Panther\unattend.xml`、`Windsys_Setup\WTDR\WTDR_Config.ini` 存在。
   - 验证已退役目录不存在（如 `-not (Test-Path Windsys_Setup\tis)`）。
6. 在 `finally` 中**先移除两个临时盘符再分离 VHD**，并在分离后执行 `mountvol /R` 清理残留卷挂载项（避免卸载带盘符的 GPT EFI 分区后在资源管理器留下幽灵盘符）：
   ```text
   select volume <efiLetter>
   remove letter=<efiLetter>
   select volume <winLetter>
   remove letter=<winLetter>
   select vdisk file="<VhdPath>"
   detach vdisk
   exit
   ```
   随后执行 `mountvol.exe /R`（并删除临时 `build_work` 目录）。

### Stage 2：`Admin` 卷全新安装（非提权）
1. 创建 VirtualBox VM（`--ostype Windows11_64 --memory 4096 --cpus 4 --firmware efi --tpm-type 2.0 --vram 128 --graphicscontroller vboxsvga --nic1 none --audio-enabled off --boot1 disk --boot2 dvd --rtcuseutc off`），SATA AHCI 控制器挂载 `admin.vhd`（port 0）与空光驱（port 1）。
2. 无头启动（`VBoxManage startvm <vm> --type headless`），每 25 秒截屏监控（约 8 分钟）：
   - 核验 Deploying 期 `WSHub` 面板正常刷新版本号与资源占用。
   - 核验首次进桌面**零 UAC 弹窗**、桌面图标/搜索样式/输入法默认英文/软件安装均符合预期。
   - 桌面稳定至少 **60 秒**，留给 `WTDR` 的 `ByeDel_Watch` 清理 `C:\Windsys_Setup\`。
3. 发送 ACPI 关机（`controlvm <vm> acpipowerbutton`），确认 `VMState="poweroff"`。
4. 复制 `admin.vhd` → `admin_clean.vhd` 作为全新安装审计快照（**切勿**将同 UUID 副本注册进 VirtualBox）。

### Stage 3：`NewAccount` 卷全新安装与中文 OOBE（非提权）
1. 用相同硬件参数创建第二台 VM，挂载 `newaccount.vhd` 并无头启动。
2. 等待约 4 分钟进入中文 OOBE 首屏，逐屏截屏 + 发送键盘扫描码完成流程（每步均先截屏确认焦点）：
   - 国家/地区（中国）→ `Enter`
   - 键盘布局（微软拼音）→ `Enter`
   - 第二键盘布局（跳过）→ `Enter`
   - 网络页（断网 + `BypassNRO=1` 显示「我没有 Internet 连接」）→ `Tab` × 2 + `Enter`
   - 许可协议（接受）→ `Enter`
   - 本地账户名 → `keyboardputstring "TestUser"` + `Enter`
   - 密码留空 → `Enter`
   - 若出现隐私设置页则按需确认；若启用 `DisablePrivacyExperience=1`，通常直接跳过进入桌面。
3. 核验首登桌面**零 UAC 弹窗**及所有用户态配置，稳定至少 **60 秒**后 ACPI 关机。

#### VirtualBox PS/2 Scancode 速查表
| 按键 / 组合键 | Scancode（make/break） |
| :--- | :--- |
| `Enter` | `1c 9c` |
| `Tab` | `0f 8f` |
| `Esc` | `01 81` |
| `Left` | `e0 4b e0 cb` |
| `Win + R` | `e0 5b 13 93 e0 db` |
| `Ctrl + Shift + Enter`（提权运行） | `1d 2a 1c 9c aa 9d` |
| `Alt + F4` | `38 3e be b8` |

### Stage 4：`OSUpdate` 原地覆盖升级（非提权）
1. 给已关机的 `Admin` VM 的 SATA port 1 挂载 Stage 1 构建的新 ISO，无头启动进入桌面。
2. `Win + R` → 输入 `powershell` → `Ctrl + Shift + Enter` → UAC `Left` + `Enter` 打开提权 PowerShell。
3. 刻意篡改两项标记键，作为原地升级确实触发 `U_Task1` 与 `D_Task1` 重申的实证：
   ```powershell
   sp 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' LaunchTo 2
   sp 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Psched' NonBestEffortLimit 20
   ```
4. 启动无交互原地升级（双卷 ISO 务必携带 `/imageindex 1` 跳过映像选择页）：
   ```powershell
   Start-Process D:\setup.exe -ArgumentList '/auto upgrade /imageindex 1 /eula accept /migratedrivers all /dynamicupdate disable /compat ignorewarning'
   ```
5. 约 45 秒后截屏确认进入蓝屏「安装 Windows 11」，随后每 45 秒截屏监控（通常 10–20 分钟）。留意中间重启阶段 `WTDR` / `WTDR.Pack` 自动接管重跑记录。
6. 升级后桌面稳定 ≥ 60 秒并视觉确认后，ACPI 关机并弹出 ISO（`--medium emptydrive`）。

### Stage 5：3 个 VHD 只读离线全量审计（UAC #2）
按顺序对 `admin_clean.vhd`、`newaccount.vhd`、`admin.vhd` 执行以下只读检查并输出 JSON 报告：
1. `diskpart` 以 **`attach vdisk readonly`** 挂载，自动定位含 `Windows\System32\config\SOFTWARE` 的卷。
2. **拷贝 Hive 副本再加载**：将 `SYSTEM`、`SOFTWARE`、`Users\<User>\NTUSER.DAT`（连同 `.LOG1` / `.LOG2` 若存在）复制到 `%TEMP%\ws_hive_audit_<label>\`，再对临时副本执行 `reg.exe load`；审计完在 `finally` 中执行 `[GC]::Collect()` + 多轮重试 `reg.exe unload`、删除临时目录并 `detach vdisk`。
3. 校验五大维度：
   - **日志与清理**：`Windows\Temp\WindsysModernOpt.log` 与 `Users\<User>\AppData\Local\Temp\WindsysModernOpt_Desktop.log` 存在且完整（检查无意外 `WARN`）、`Windows\Temp\WindsysModernOpt_FirstLogon.done` 幂等标记存在且日志记录 `[DEPLOY/FirstLogon]` 执行、`DISM /Get-ReservedStorageState` 与配置一致（开启禁用时为 `Disabled`）、无已退役组件引用、`C:\Windsys_Setup` 已被 `ByeDel` 清理。
   - **部署界面与壁纸/锁屏**：`WSHub` 部署期截图确认全屏纯黑无边框衬底（左上及顶部边缘零白线、正常退出）；配置自定义壁纸/锁屏时确认 `Windows\Web\Wallpaper\Windsys\` 与 `Windows\Web\Screen\Windsys_LockScreen.jpg` 持久化存在、`DesktopSpotlight\Settings\EnabledState=0`、`SubscribedContent-338387Enabled=0`、`RotatingLockScreenEnabled=0`、桌面日志记录 WinRT `LockScreen::SetImageFileAsync` 成功，且未写入 `PersonalizationCSP` 组策略锁定。
   - **安全红线**：`ScheduledDefrag` 任务文件存在、`defragsvc\Start != 4`、`BootExecute` 含 `autocheck autochk *`、`mpssvc\Start == 2`、防火墙三配置档按策略关闭、Defender 默认未写入 `DisableRealtimeMonitoring`、`PcaSvc\Start != 4`（启用 `disablePca` 时仅验证 `AppCompat\DisablePCA=1`）、`EdgeWebView2\...\msedgewebview2.exe` 完好。
   - **机器级策略**：`SYSTEM` / `SOFTWARE` 对应键值与注册表类型（如 `Shell Extensions\Blocked` 为 0 字节 `REG_SZ` 空串；关闭资讯/小组件时 `Dsh\AllowNewsAndInterests=0` 且 `Windows Feeds\EnableFeeds=0`）。
   - **用户级策略**：`NTUSER.DAT` 对应键值与精确二进制类型（如 `Explorer\Link` 必须为 4 字节 `REG_BINARY 00000000`）。
   - **原地升级复原证据**：`LaunchTo` 从 `2` 恢复为 `1`、`Psched\NonBestEffortLimit` 从 `20` 恢复为 `0`，且升级后日志时间戳晚于首次安装。

---

## 3. Win11 26H2 实测踩坑与经验沉淀

1. **50 GB 磁盘会被 `setup.exe` 原地升级拦截**：Win11 26H2 `setup.exe` 会硬校验「系统磁盘需要为 64 GB 或更大」（即便 TPM/CPU/RAM/安全启动均已放行）。**解决**：Stage 1 一律直接创建 **70 GB 动态 VHD**（已创建的动态 VHD 可关机后用 `VBoxManage modifymedium disk <vhd> --resize 71680`，开机后执行 `Update-Disk -Number 0; Resize-Partition -DriveLetter C -Size (Get-PartitionSupportedSize -DriveLetter C).SizeMax` 无损扩容）。
2. **`OSUpdate` 会将旧临时日志归档至 `Windows.old`**：升级后 `WindsysModernOpt_Desktop.log` 中的 `Restarted Explorer cleanly` 计数仍为 `1` 而非累计 `2`。**解决**：以**日志时间戳跳变**与**升级前篡改标记键复原**作为重申证据，切勿硬断言累计重启次数 ≥ 2。
3. **`oobeSystem` `AsynchronousCommand` 的提权语义**：`NewAccount` 卷在 OOBE 建号后，初始账户（如 `TestUser`）属于 `Administrators` 组，`WTDR -FirstDesktop` 在 `oobeSystem` 下会以提权令牌无弹窗运行（日志 `Elevated=True`）。如需专门测试非提权分支（`if ($isElevated)` 跳过逻辑），需另建标准非管理员账户登录后手动执行脚本验证。
4. **`UCPD.sys` 在线保护键**：Win11 24H2–26H2 会在线拦截 `DeviceRegion` 等受保护注册表项写入（`TaskbarDa` 与 `ShellFeedsTaskbarViewMode` 用户键已移除，统一由不被拦截的官方机器级策略 `Dsh\AllowNewsAndInterests=0` / `Windows Feeds\EnableFeeds=0` 接管）。**解决**：受保护项以 `offline_reg/` 离线预置为主，在线脚本捕获访问拒绝后记录 `INFO` 优雅降级。
5. **只读卷无法直接 `reg.exe load`**：Windows 内核加载 Hive 需要读写日志回放权限。**解决**：始终先将 Hive 本体及 `.LOG1`/`.LOG2` 拷贝至 `%TEMP%` 临时目录再挂载，兼顾 100% 镜像只读完整性与零锁冲突。
6. **双卷 ISO 原地升级交互页**：不传 `/imageindex 1` 时 `setup.exe` 会停在「选择映像」页。**解决**：命令行显式携带 `/imageindex 1` 实现全自动无人值守升级。
7. **切勿挂载外部 WinPE `autounattend.xml`**：外部应答文件会覆写镜像内 `Windows\Panther\unattend.xml`，导致 `WTDR` 生命周期失效。
8. **`detach vdisk` 前未移除 GPT EFI 分区盘符会留下幽灵盘符（如 `Y:`、`Z:` 与 `MountedDevices` `X:`）**：Windows 下给动态 VHD 的 EFI 分区分配临时盘符后直接 `detach vdisk`，内核可能遗留悬空 DOS 设备符号链接（`QueryDosDeviceW` 仍指向已分离的 `\Device\HarddiskVolumeXX`，资源管理器与 `Win32_LogicalDisk` 显示空盘/不可访问），且 `HKLM\SYSTEM\MountedDevices` 会残留已移除盘符。**预防**：如 Stage 1 第 6 步所示，在 `detach vdisk` 前必须先执行 `remove letter=<efiLetter>` 与 `remove letter=<winLetter>`（或 `mountvol <efiLetter>: /D`），分离后补跑 `mountvol /R`。**免重启修复**：提权确认目标盘符无活动卷/分区且目标路径不属于 `C:`–`F:` 等在用盘后，调用 `DefineDosDeviceW(7, "<L>:", "<rawTarget>")`（`DDD_RAW_TARGET_PATH | DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE`）移除悬空符号链接、发送 `SHChangeNotify(SHCNE_DRIVEREMOVED)` 刷新资源管理器，最后运行 `mountvol.exe /R`。

---

## 4. 后续新功能复用指南

- **新增调优开关 / 离线策略**：在 Stage 5 审计脚本中同步补充对应 `SYSTEM`/`SOFTWARE`/`NTUSER.DAT` 值与类型断言；若支持 `OSUpdate` 重申，将其加入 Stage 4 篡改复原标记列表。
- **新增预装软件或自定义 `WTDR.Pack`**：在 Stage 5 补充安装路径与快捷方式检查，并核验 `Pack_Config.ini` 编码为 GBK + CRLF、无 `.vbs`。
- **适配 Win11 新版本（如 27H2）**：重点观察 Stage 2/3 截图与 Stage 5 桌面日志中新增的 `UCPD` 提示、`Oobe.xml` 地区重置行为以及 `EdgeWebView2` 目录结构变化。
- **验证可选敏感开关（EEA / `runOOSU10`）**：复用同一 5 阶段流水线，仅需复制 `m2-verify.yaml` 并打开对应开关；EEA 场景重点断言 `DeviceRegion` 与 `EdgeWebView2` 完整保留，`runOOSU10` 场景重点断言显式设为 `false` 的开关未被 `ooshutup10.cfg` 覆盖。

---

## 5. 标准验收后清理命令

```powershell
$VBox = 'C:\Program Files\Oracle\VirtualBox\VBoxManage.exe'
foreach ($vm in @('Windsys_M2_Admin', 'Windsys_M2_NewAccount')) {
    & $VBox unregistervm $vm --delete-all
}
Remove-Item -LiteralPath 'd:\WindsysWorkflow\work\vm_verify' -Recurse -Force
& $VBox list vms
```

*(如提示 VHD 仍被占用，先确认无 `VirtualBox` 进程运行及无 `diskpart` 残留挂载，再执行删除。)*
