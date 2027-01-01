export interface OptionHelpItem {
  id: string;
  title: string;
  what: string;
  recommended: string;
  notes: string;
}

export interface AppxItem {
  id: string;
  name: string;
  group: 'recommended_keep' | 'system_inbox' | 'bloat_and_ai';
  description: string;
  defaultKeepStandard: boolean;
  defaultKeepLtsc: boolean;
}

export interface EeaCountryMeta {
  code: string;
  geoId: number;
  zhName: string;
  enName: string;
  group: 'eu' | 'efta';
}

export interface TweakItem {
  id: string;
  group: string;
  target: string;
  layers?: string[];
  tisKey?: string;
  legacyTisKey?: string;
  forcedByEea?: boolean;
  minBuild?: number;
  name: string;
  description: string;
  detail?: {
    what: string;
    recommended: string;
    notes: string;
  };
  risk: 'safe' | 'caution' | 'security';
  type: 'bool' | 'enum';
  options?: string[];
  defaultValue: boolean | string;
}

export interface PackItem {
  id: string;
  name: string;
  category: string;
  packFilePattern: string;
  packNameTemplate?: string;
  defaultPackFile: string;
  sourceType?: string;
  coreTracked?: boolean;
  downloadUrl?: string;
  fallbackDownloadUrl?: string;
  manualDownloadUrl?: string;
  silentArgs?: string;
  msiArgs?: string;
  exeFallbackArgs?: string;
  isMsi?: boolean;
  firstDesktop: boolean;
  osUpdate: boolean;
  defaultEnabled: boolean;
  supportsMode?: boolean;
  defaultMode?: string;
  modes?: Record<string, string>;
  description: string;
}

export type PackRunTiming = 'pack_default' | 'deploy' | 'desktop';

export type PackOrderCustomize = '' | 'BeforeTask' | 'AfterTask';

export type ImportIntent = 'auto' | 'wtdr_pack';

export interface WtdrPackMeta {
  title: string;
  configVer: string;
  sys: string;
  arch: string;
  applyPath: string;
  runTiming: string;
  setupPath: string;
  beforeTasks: string[];
  afterTasks: string[];
}

export interface CustomPackManifestItem {
  id: string;
  file: string;
  title: string;
  description: string;
  sourceKind?: 'wtdr_pack' | 'executable' | 'script' | 'appx';
  silentArgs: string;
  mainFile: string;
  runTiming?: PackRunTiming;
  hideWindow?: boolean;
  noWait?: boolean;
  hasVbsWarning?: boolean;
  packMeta?: WtdrPackMeta;
  firstDesktop: boolean;
  osUpdate: boolean;
  importedAt: string;
}

export interface ToolboxItem {
  id: string;
  name: string;
  shortcutName: string;
  category: string;
  enabled: boolean;
  sourceType: string;
  coreTracked?: boolean;
  scrapeOnly?: boolean;
  pageUrl?: string;
  downloadUrl?: string;
  manualDownloadUrl?: string;
  runtimeRelPath?: string;
  repo?: string;
  importMode?: 'portable_toolbox' | 'manual_installer';
  customRelPath?: string;
  targetSubDir: string;
  targetExe: string;
  description: string;
}

export type SoftwareUpdateState =
  | 'unchecked'
  | 'up_to_date'
  | 'update_available'
  | 'missing'
  | 'local_only'
  | 'check_failed'
  | 'update_failed';

export type SoftwareUpdateCategory =
  | 'update_available'
  | 'up_to_date'
  | 'cannot_update'
  | 'skipped';

export interface SoftwareUpdateItem {
  id: string;
  name?: string;
  kind: 'pack' | 'toolbox';
  category?: SoftwareUpdateCategory;
  updatable: boolean;
  hasUpdate: boolean;
  status: SoftwareUpdateState;
  reason?: string;
  localVersion?: string;
  remoteVersion?: string;
  localFile?: string;
  localAvailable?: boolean;
  localSource?: string;
  error?: string;
  manualDownloadUrl?: string;
}

export interface UpdateCenterSession {
  open: boolean;
  scope: 'packs' | 'toolbox' | 'all';
  checkedAt: string;
  items: SoftwareUpdateItem[];
  updatingTaskId: string | null;
  targetKeys: string[];
  currentKey: string | null;
  updatedKeys: string[];
  failedMap: Record<string, string>;
}

export interface ReplaceTarget {
  kind: 'pack' | 'toolbox';
  id: string;
  initialPath?: string;
  errorHint?: string;
  dropNonce?: number;
}

export interface VolumeItem {
  key: string;
  inherit: boolean;
  enableAdminUser: boolean;
  skipOobe: boolean;
  customUser: string;
  adminGroup: boolean;
  nameTemplate: string;
  descTemplate: string;
}

export interface CustomPackRef {
  id?: string;
  file: string;
  title?: string;
  runTiming?: PackRunTiming;
  firstDesktop?: boolean;
  osUpdate?: boolean;
}

export interface OutDateConfig {
  mode: 'days_after_build' | 'fixed_date';
  expireDays: number;
  fixedDate: string;
  title: string;
  message: string;
  actionUrl: string;
  actionButtonText: string;
  countdownSeconds: number;
}

export interface ProfileData {
  meta: {
    code: string;
    version: string;
    website: string;
    registeredOrganization: string;
    registeredOwner: string;
    timeZone: string;
    workgroup: string;
  };
  source: {
    editionIndex: number;
    editionName: string;
  };
  bypass: {
    hardwareChecks: boolean;
    oobeBypassNro: boolean;
    preventBitLockerAutoEncrypt: boolean;
    hideUnsupportedHardwareWatermark: boolean;
  };
  features: {
    removeRecall: boolean;
    builtinSudoMode: string;
  };
  eeaRegion: {
    mode?: 'off' | 'edge_only' | 'eea';
    enabled: boolean;
    country: string;
    syncUserGeo: boolean;
    uninstallEdge: boolean;
  };
  likeLtsc: {
    pauseFeatureUpdates: boolean;
    targetReleaseVersion: string;
  };
  appx: {
    mode?: 'keep_selected' | 'remove_list';
    strict: boolean;
    keepList?: string[];
    extraRemoveList?: string[];
    removeList?: string[];
  };
  deployUi: {
    wtdrTakeover: boolean;
    wshub: boolean;
    outDateWarning: boolean;
    outDate?: OutDateConfig;
    oobeBlackTheme: boolean;
    wallpaper: string;
    lockScreenWallpaper?: string;
    hostname: { enabled: boolean; mode: number; name: string };
    uacLevel: number;
    driveLetterRestore: boolean;
    osUpdateHook: boolean;
    cleanupSetupDir: boolean;
  };
  securityAndTweaks: Record<string, boolean | string>;
  packs: {
    customPacks?: Array<string | CustomPackRef>;
    packOrder?: string[];
    deployOrderCustomize?: PackOrderCustomize;
    desktopOrderCustomize?: PackOrderCustomize;
    [key: string]: unknown;
  };
  drivers: {
    injectToInstallWim: boolean;
    injectToBootWim: boolean;
    copyToIso: boolean;
    path: string;
  };
  volumes: VolumeItem[];
  output: {
    imageName: string;
    iso: boolean;
    esd: boolean;
    wim: boolean;
    compress: string;
    threads?: string | number;
    isoLabel: string;
    optimizeWim: boolean;
  };
}

export interface ToolboxItemAvailability {
  id: string;
  available: boolean;
  sourceLocation: 'builtin' | 'runtime' | 'custom' | 'cache' | 'legacy' | 'missing' | string;
  requiresWindsysToolsPlus: boolean;
  onlineUpdatable: boolean;
}

export interface WindsysToolsPlusStatus {
  state: 'installed' | 'partial' | 'missing' | string;
  installed: boolean;
  presentCount: number;
  totalCount: number;
  requiredPackIds: string[];
  missingPackIds: string[];
  missingPackNames: string[];
  missingToolboxIds: string[];
  missingToolboxNames: string[];
  downloadUrl: string;
}

export interface CatalogBundle {
  repoRoot: string;
  appx: { apps: AppxItem[] };
  optionsHelp: { items: OptionHelpItem[] };
  tweaks: { tweaks: TweakItem[]; forcedDisabledTisKeys: string[] };
  packs: { packs: PackItem[] };
  toolbox: { tools: ToolboxItem[] };
  toolboxAvailability?: Record<string, ToolboxItemAvailability>;
  windsysToolsPlus?: WindsysToolsPlusStatus;
  localPacks: Array<{ name: string; sizeMb: number }>;
  customPacksManifest: CustomPackManifestItem[];
  tools: {
    sevenZip: boolean;
    oscdimg: boolean;
    wimlib: boolean;
    wshubBuilt: boolean;
    rustEngine?: boolean;
  };
  eeaCountries?: EeaCountryMeta[];
  eeaLinkedTweakIds?: string[];
  builtinProfiles?: string[];
  defaultProfile?: ProfileData | null;
}

export interface ImportInspection {
  Path: string;
  IsDirectory: boolean;
  Kind: string;
  SuggestedMode: 'portable_toolbox' | 'silent_install' | 'manual_installer' | 'import_wtdr_pack';
  SuggestedSilentArgs: string;
  SuggestedName: string;
  SuggestedId: string;
  SignatureNote: string;
  CandidateExes: string[];
  SizeBytes: number;
  IsWtdrPack?: boolean;
  WtdrPackMeta?: WtdrPackMeta | null;
  HasVbsWarning?: boolean;
  SuggestedRunTiming?: PackRunTiming;
  SuggestedHideWindow?: boolean;
  SuggestedNoWait?: boolean;
}

export type UpdateEvent =
  | { type: 'check_item'; item: SoftwareUpdateItem }
  | {
      type: 'check_summary';
      total: number;
      updatable: number;
      up_to_date: number;
      cannot_update: number;
    }
  | { type: 'update_start'; kind: 'pack' | 'toolbox' | string; id: string; name: string }
  | { type: 'update_ok'; kind: 'pack' | 'toolbox' | string; id: string; detail: string }
  | { type: 'update_fail'; kind: 'pack' | 'toolbox' | string; id: string; error: string };

export interface TaskUpdateEvent {
  taskId: string;
  event: UpdateEvent;
}

export interface TaskLogEvent {
  taskId: string;
  stream: 'stdout' | 'stderr' | 'system';
  line: string;
}

export interface TaskDoneEvent {
  taskId: string;
  code: number;
  ok: boolean;
  cancelled?: boolean;
}

export interface ScannedEdition {
  index: number;
  name: string;
  editionId: string;
  build: string;
  spBuild: string;
  buildVer: string;
  arch: string;
}

export interface ScannedAppxPackage {
  id: string;
  version: string;
  inCatalog: boolean;
  catalogGroup: string;
  name: string;
  description: string;
}

export interface ImageAppxScanResult {
  ok: boolean;
  sourcePath: string;
  resolvedWimPath: string;
  selectedIndex: number;
  selectedEdition: string;
  buildVer: string;
  arch: string;
  scanner: 'wimlib' | '7zip';
  elapsedMs: number;
  totalFound: number;
  frameworkCount: number;
  editions: ScannedEdition[];
  packages: ScannedAppxPackage[];
  unknownPackages: Array<{ id: string; version: string }>;
  missingCatalogIds: string[];
  hasEmbeddedProfile?: boolean;
  embeddedProfileYaml?: string;
}

export type ThemeMode = 'system' | 'dark' | 'light';

export type NavView =
  | 'source'
  | 'deploy'
  | 'tweaks'
  | 'appx'
  | 'software'
  | 'build'
  | 'tasks'
  | 'settings';

export interface ProfileListItem {
  name: string;
  fileName: string;
  builtin: boolean;
  baseProfile?: string | null;
}

export type ProxyMode = 'auto' | 'manual' | 'direct';

export interface ResolvedProxy {
  mode: ProxyMode;
  url: string | null;
  source: 'manual' | 'windows_system' | 'windows_pac' | 'env' | 'direct';
  detail: string;
}

export interface LocalProxyCandidate {
  url: string;
  port: number;
  label: string;
}

export interface ProxyDiagnostics {
  effective: ResolvedProxy;
  systemProxyEnabled: boolean;
  systemProxyRaw: string;
  pacUrl: string;
  envProxy: string | null;
  localCandidates: LocalProxyCandidate[];
}

export interface AppUpdateInfo {
  currentVersion: string;
  latestAppVersion: string;
  releaseTag: string;
  releaseName: string;
  releaseUrl: string;
  publishedAt: string;
  body: string;
  hasUpdate: boolean;
  proxySource: string;
}

export interface StudioPrefs {
  theme: ThemeMode;
  lastWorkspace: string | null;
  lastProfile?: string | null;
  sidebarCollapsed: boolean;
  inspectorOpen: boolean;
  notificationsEnabled: boolean;
  proxyMode: ProxyMode;
  defaultProxy: string;
  saveProfileSidecar: boolean;
  embedProfileInImage: boolean;
  ignoredAppUpdateVersion: string | null;
  windowWidth: number | null;
  windowHeight: number | null;
  windowX: number | null;
  windowY: number | null;
  windowMaximized: boolean;
}

export interface TaskRecord {
  id: string;
  kind:
    | 'check_updates'
    | 'rebuild_toolbox'
    | 'update_tools'
    | 'update_all'
    | 'update_packs'
    | 'update_toolbox'
    | 'scan_image'
    | 'build_image';
  label: string;
  status: 'running' | 'completed' | 'failed' | 'cancelled';
  startedAt: number;
  endedAt?: number;
  exitCode?: number;
  lastLine?: string;
  lines: Array<{ stream: 'stdout' | 'stderr' | 'system'; line: string; ts: number }>;
}

export interface ToastItem {
  id: string;
  message: string;
  tone: 'neutral' | 'success' | 'warning' | 'danger';
  durationMs?: number;
  action?: { label: string; onClick: () => void };
}

export interface UacHandoffState {
  startedAt: number;
  profileName: string;
  outputDir: string;
  expectedSidecar: boolean;
  expectedEmbed: boolean;
}

export interface BuildProgressOutput {
  path: string;
  name: string;
  sizeGb: number;
}

export interface BuildProgressSnapshot {
  runId: string;
  pid?: number;
  state: 'running' | 'completed' | 'failed';
  profile: string;
  outputDir: string;
  stageIndex: number;
  stageTotal: number;
  stageKey: string;
  stageName: string;
  stagePercent: number;
  overallPercent: number;
  elapsedSec: number;
  etaSec: number;
  detail: string;
  error?: string;
  updatedAt: string;
  outputs?: BuildProgressOutput[];
}

export interface SnapshotCandidate {
  origin: 'external_file' | 'embedded_image';
  label: string;
  path?: string;
  yaml: string;
  data: ProfileData;
}
