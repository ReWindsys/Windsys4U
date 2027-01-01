import type { OutDateConfig, ProfileData, VolumeItem } from '../types';

export interface HostnameValidationResult {
  valid: boolean;
  error?: string;
  maxLength: number;
  length: number;
  resolvedName: string;
  preview: string;
}

export function resolveEditionShort(editionId?: string | null): string {
  const trimmed = String(editionId || '').trim();
  if (!trimmed) return 'Pro';
  switch (trimmed.toLowerCase()) {
    case 'professional':
      return 'Pro';
    case 'professionalworkstation':
      return 'ProWS';
    case 'professionaleducation':
      return 'ProEdu';
    case 'core':
      return 'Home';
    case 'coresinglelanguage':
      return 'HomeSL';
    case 'corecountryspecific':
      return 'HomeCN';
    case 'enterprise':
      return 'Ent';
    case 'enterprises':
      return 'LTSC';
    case 'iotenterprise':
      return 'IoTEnt';
    case 'iotenterprises':
      return 'IoTLTSC';
    case 'education':
      return 'Edu';
    default:
      return trimmed;
  }
}

export function resolveSourceTemplateVars(
  scan?: { buildVer?: string | null; arch?: string | null; selectedEdition?: string | null } | null,
  profile?: Partial<ProfileData> | null
): Record<string, string> {
  const buildVer = String(scan?.buildVer || '').trim();
  const isWin10 = isWindows10Build(buildVer);
  const archRaw = String(scan?.arch || '').trim().toUpperCase();
  const editionRaw = String(scan?.selectedEdition || profile?.source?.editionName || '').trim();
  const arch = archRaw || 'X64';
  const edition = editionRaw || 'Professional';
  const editionShort = resolveEditionShort(edition);
  const rawCode = String(profile?.meta?.code || 'Standard');
  const rawVersion = String(profile?.meta?.version || '${date(YYMMDD)}');
  const code = expandDateTemplate(rawCode);
  const version = expandDateTemplate(rawVersion, { code });
  return {
    os: isWin10 ? 'Win10' : 'Win11',
    osShort: isWin10 ? 'W10' : 'W11',
    arch,
    edition,
    editionShort,
    code,
    version,
    buildver: buildVer || '<buildver>',
  };
}

export function validateHostname(
  enabled: boolean,
  mode: number,
  rawName: string,
  templateVars?: Record<string, string>
): HostnameValidationResult {
  const fallbackVars: Record<string, string> = {
    os: 'Win11',
    osShort: 'W11',
    arch: 'X64',
    edition: 'Professional',
    editionShort: 'Pro',
    ...templateVars,
  };
  const expanded = expandDateTemplate(rawName || '', fallbackVars);
  const trimmed = expanded.trim();
  const maxLength = mode === 1 ? 15 : mode === 3 ? 7 : 0;

  if (!enabled) {
    return {
      valid: true,
      maxLength,
      length: trimmed.length,
      resolvedName: trimmed,
      preview: '保持系统默认随机名称',
    };
  }
  if (mode === 2) {
    return {
      valid: true,
      maxLength: 0,
      length: 0,
      resolvedName: '',
      preview: `${getCompactDate()}123456789（由 WTDR 自动生成）`,
    };
  }
  if (!trimmed) {
    return {
      valid: false,
      error: mode === 1 ? '请输入固定主机名（1–15 字符）。' : '请输入主机名前缀（1–7 字符）。',
      maxLength,
      length: 0,
      resolvedName: '',
      preview: '',
    };
  }
  if (!/^[A-Za-z0-9-]+$/.test(trimmed)) {
    const badChars = Array.from(new Set(trimmed.replace(/[A-Za-z0-9-]/g, '').split(''))).join(' ');
    return {
      valid: false,
      error: `含不允许的字符：${badChars || '非 ASCII'}。仅支持英文字母 (A-Z/a-z)、数字 (0-9) 与连字符 (-)。`,
      maxLength,
      length: trimmed.length,
      resolvedName: trimmed,
      preview: '',
    };
  }
  if (trimmed.startsWith('-') || trimmed.endsWith('-')) {
    return {
      valid: false,
      error: '主机名或前缀不能以连字符 (-) 开头或结尾。',
      maxLength,
      length: trimmed.length,
      resolvedName: trimmed,
      preview: '',
    };
  }
  if (mode === 1) {
    if (trimmed.length > 15) {
      return {
        valid: false,
        error: `模式 1 最多允许 15 个字符（当前 ${trimmed.length} 个）。`,
        maxLength,
        length: trimmed.length,
        resolvedName: trimmed,
        preview: '',
      };
    }
    if (/^\d+$/.test(trimmed)) {
      return {
        valid: false,
        error: 'Windows NetBIOS 主机名不能为纯数字，请至少包含一个字母或连字符。',
        maxLength,
        length: trimmed.length,
        resolvedName: trimmed,
        preview: '',
      };
    }
    return {
      valid: true,
      maxLength,
      length: trimmed.length,
      resolvedName: trimmed,
      preview: trimmed,
    };
  }

  // Mode 3: <prefix>-YYMMDD<random digits padded to 15 chars>
  if (trimmed.length > 7) {
    return {
      valid: false,
      error: `模式 3 前缀最多 7 个字符（当前 ${trimmed.length} 个），以保证加上 -YYMMDD 与随机数后不超过 15 位。`,
      maxLength,
      length: trimmed.length,
      resolvedName: trimmed,
      preview: '',
    };
  }
  const datePart = getCompactDate();
  const base = `${trimmed}-${datePart}`;
  const remain = Math.max(0, 15 - base.length);
  const randSample = '4829163'.slice(0, remain);
  return {
    valid: true,
    maxLength,
    length: trimmed.length,
    resolvedName: trimmed,
    preview: `${base}${randSample}`,
  };
}

export interface TargetReleaseValidationResult {
  valid: boolean;
  normalized: string;
  error?: string;
}

export function validateTargetReleaseVersion(
  enabled: boolean,
  rawVersion: string
): TargetReleaseValidationResult {
  const normalized = (rawVersion || '').trim().toUpperCase();
  if (!enabled || !normalized) {
    return { valid: true, normalized };
  }
  if (!/^\d{2}H[12]$/.test(normalized)) {
    return {
      valid: false,
      normalized,
      error: `版本号「${rawVersion.trim()}」格式无效，请填入如 24H2 / 25H2 / 26H2，或留空以自动探测源镜像版本。`,
    };
  }
  return { valid: true, normalized };
}

function getCompactDate(): string {
  const now = new Date();
  const yy = String(now.getFullYear()).slice(-2);
  const mm = String(now.getMonth() + 1).padStart(2, '0');
  const dd = String(now.getDate()).padStart(2, '0');
  return `${yy}${mm}${dd}`;
}

export const DEFAULT_OUTDATE_CONFIG: OutDateConfig = {
  mode: 'days_after_build',
  expireDays: 180,
  fixedDate: '',
  title: '系统镜像版本提醒',
  message: '当前安装的系统镜像构建于 ${buildDate}（距今已 ${elapsedDays} 天），建议确认是否已有更新版本。',
  actionUrl: '',
  actionButtonText: '访问发布页',
  countdownSeconds: 0,
};

export function normalizeOutDateConfig(raw?: Partial<OutDateConfig> | null): OutDateConfig {
  const extra: Record<string, unknown> = isRecord(raw) ? { ...raw } : {};
  return {
    ...extra,
    mode: raw?.mode === 'fixed_date' ? 'fixed_date' : 'days_after_build',
    expireDays: typeof raw?.expireDays === 'number' && Number.isFinite(raw.expireDays) ? raw.expireDays : DEFAULT_OUTDATE_CONFIG.expireDays,
    fixedDate: typeof raw?.fixedDate === 'string' ? raw.fixedDate : '',
    title: typeof raw?.title === 'string' && raw.title.trim() ? raw.title : DEFAULT_OUTDATE_CONFIG.title,
    message: typeof raw?.message === 'string' && raw.message.trim() ? raw.message : DEFAULT_OUTDATE_CONFIG.message,
    actionUrl: typeof raw?.actionUrl === 'string' ? raw.actionUrl : '',
    actionButtonText: typeof raw?.actionButtonText === 'string' && raw.actionButtonText.trim() ? raw.actionButtonText : DEFAULT_OUTDATE_CONFIG.actionButtonText,
    countdownSeconds: typeof raw?.countdownSeconds === 'number' && Number.isFinite(raw.countdownSeconds) ? Math.max(0, raw.countdownSeconds) : 0,
  } as OutDateConfig;
}

export function expandDateTemplate(
  template: string,
  vars?: Record<string, string>,
  now = new Date()
): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  const yyyy = String(now.getFullYear());
  const yy = yyyy.slice(-2);
  const mm = pad(now.getMonth() + 1);
  const dd = pad(now.getDate());
  const hh = pad(now.getHours());
  const mi = pad(now.getMinutes());
  const ss = pad(now.getSeconds());

  let result = String(template || '').replace(/\$\{date\(([^)]+)\)\}/g, (_m, fmt: string) => {
    let out = '';
    for (let i = 0; i < fmt.length; ) {
      const rest = fmt.slice(i);
      if (rest.startsWith('YYYY') || rest.startsWith('yyyy')) {
        out += yyyy;
        i += 4;
      } else if (rest.startsWith('YY') || rest.startsWith('yy')) {
        out += yy;
        i += 2;
      } else if (rest.startsWith('MM')) {
        out += mm;
        i += 2;
      } else if (rest.startsWith('DD') || rest.startsWith('dd')) {
        out += dd;
        i += 2;
      } else if (rest.startsWith('HH')) {
        out += hh;
        i += 2;
      } else if (rest.startsWith('mm')) {
        out += mi;
        i += 2;
      } else if (rest.startsWith('ss')) {
        out += ss;
        i += 2;
      } else {
        out += fmt[i];
        i += 1;
      }
    }
    return out;
  });

  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      result = result.split(`\${${k}}`).join(v);
    }
  }
  return result;
}

const DEFAULT_VOLUME: VolumeItem = {
  key: 'Custom1',
  inherit: false,
  enableAdminUser: false,
  skipOobe: false,
  customUser: '',
  adminGroup: false,
  nameTemplate: '${os} ${editionShort} (${code}_${buildver})',
  descTemplate: '${os} ${editionShort} (${code}_${buildver})',
};

export interface EeaCountryMeta {
  code: string;
  geoId: number;
  zhName: string;
  enName: string;
  group: 'eu' | 'efta';
}

export const EEA_COUNTRIES: readonly EeaCountryMeta[] = [
  // EU 27 (sorted by ISO code)
  { code: 'AT', geoId: 14, zhName: '奥地利', enName: 'Austria', group: 'eu' },
  { code: 'BE', geoId: 21, zhName: '比利时', enName: 'Belgium', group: 'eu' },
  { code: 'BG', geoId: 35, zhName: '保加利亚', enName: 'Bulgaria', group: 'eu' },
  { code: 'CY', geoId: 59, zhName: '塞浦路斯', enName: 'Cyprus', group: 'eu' },
  { code: 'CZ', geoId: 75, zhName: '捷克', enName: 'Czechia', group: 'eu' },
  { code: 'DE', geoId: 94, zhName: '德国', enName: 'Germany', group: 'eu' },
  { code: 'DK', geoId: 61, zhName: '丹麦', enName: 'Denmark', group: 'eu' },
  { code: 'EE', geoId: 70, zhName: '爱沙尼亚', enName: 'Estonia', group: 'eu' },
  { code: 'ES', geoId: 217, zhName: '西班牙', enName: 'Spain', group: 'eu' },
  { code: 'FI', geoId: 77, zhName: '芬兰', enName: 'Finland', group: 'eu' },
  { code: 'FR', geoId: 84, zhName: '法国', enName: 'France', group: 'eu' },
  { code: 'GR', geoId: 98, zhName: '希腊', enName: 'Greece', group: 'eu' },
  { code: 'HR', geoId: 108, zhName: '克罗地亚', enName: 'Croatia', group: 'eu' },
  { code: 'HU', geoId: 109, zhName: '匈牙利', enName: 'Hungary', group: 'eu' },
  { code: 'IE', geoId: 68, zhName: '爱尔兰', enName: 'Ireland', group: 'eu' },
  { code: 'IT', geoId: 118, zhName: '意大利', enName: 'Italy', group: 'eu' },
  { code: 'LT', geoId: 141, zhName: '立陶宛', enName: 'Lithuania', group: 'eu' },
  { code: 'LU', geoId: 147, zhName: '卢森堡', enName: 'Luxembourg', group: 'eu' },
  { code: 'LV', geoId: 140, zhName: '拉脱维亚', enName: 'Latvia', group: 'eu' },
  { code: 'MT', geoId: 163, zhName: '马耳他', enName: 'Malta', group: 'eu' },
  { code: 'NL', geoId: 176, zhName: '荷兰', enName: 'Netherlands', group: 'eu' },
  { code: 'PL', geoId: 191, zhName: '波兰', enName: 'Poland', group: 'eu' },
  { code: 'PT', geoId: 193, zhName: '葡萄牙', enName: 'Portugal', group: 'eu' },
  { code: 'RO', geoId: 200, zhName: '罗马尼亚', enName: 'Romania', group: 'eu' },
  { code: 'SE', geoId: 221, zhName: '瑞典', enName: 'Sweden', group: 'eu' },
  { code: 'SI', geoId: 212, zhName: '斯洛文尼亚', enName: 'Slovenia', group: 'eu' },
  { code: 'SK', geoId: 143, zhName: '斯洛伐克', enName: 'Slovakia', group: 'eu' },
  // EFTA-EEA 3
  { code: 'IS', geoId: 110, zhName: '冰岛', enName: 'Iceland', group: 'efta' },
  { code: 'LI', geoId: 145, zhName: '列支敦士登', enName: 'Liechtenstein', group: 'efta' },
  { code: 'NO', geoId: 177, zhName: '挪威', enName: 'Norway', group: 'efta' },
];

export type EeaRegionMode = 'off' | 'edge_only' | 'eea';

export function resolveEeaMode(eea?: Partial<ProfileData['eeaRegion']> | null): EeaRegionMode {
  const raw = String(eea?.mode || '').trim().toLowerCase();
  if (raw === 'off' || raw === 'edge_only' || raw === 'eea') {
    return raw;
  }
  return eea?.enabled ? 'eea' : 'off';
}

export const EEA_COUNTRY_CODES: ReadonlySet<string> = new Set(EEA_COUNTRIES.map((c) => c.code));

export const EEA_LINKED_TWEAK_IDS = [
  'disableLockScreenWidgets',
  'disableSearchHighlights',
  'disableWindowsBackup',
  'disableScoobe',
  'disableStartAccountNotifications',
  'hideExplorerCloudRecommendations',
] as const;

export const EEA_LINKED_TWEAK_ID_SET: ReadonlySet<string> = new Set(EEA_LINKED_TWEAK_IDS);

export function formatEeaCountryLabel(
  code: string,
  countries?: readonly EeaCountryMeta[]
): string {
  const list = countries && countries.length > 0 ? countries : EEA_COUNTRIES;
  const norm = String(code || '').trim().toUpperCase();
  const entry =
    list.find((c) => c.code === norm) ??
    list.find((c) => c.code === 'IE') ??
    list[0];
  return `${entry.zhName} ${entry.enName} · ${entry.code} (GeoID ${entry.geoId})`;
}

const DEFAULT_PROFILE_DATA: ProfileData = {
  meta: {
    code: 'Standard',
    version: '${date(YYMMDD)}',
    website: '',
    registeredOrganization: 'Windsys',
    registeredOwner: 'WindowsUser',
    timeZone: 'China Standard Time',
    workgroup: 'WORKGROUP',
  },
  source: {
    editionIndex: 1,
    editionName: 'Professional',
  },
  bypass: {
    hardwareChecks: true,
    oobeBypassNro: true,
    preventBitLockerAutoEncrypt: true,
    hideUnsupportedHardwareWatermark: true,
  },
  features: {
    removeRecall: true,
    builtinSudoMode: 'inline',
  },
  eeaRegion: {
    mode: 'off',
    enabled: false,
    country: 'IE',
    syncUserGeo: false,
    uninstallEdge: false,
  },
  likeLtsc: {
    pauseFeatureUpdates: false,
    targetReleaseVersion: '',
  },
  appx: {
    mode: 'keep_selected',
    strict: false,
    keepList: [],
    extraRemoveList: [],
  },
  deployUi: {
    wtdrTakeover: true,
    wshub: true,
    outDateWarning: false,
    outDate: { ...DEFAULT_OUTDATE_CONFIG },
    oobeBlackTheme: true,
    wallpaper: 'runtime/wtdr/Wallpaper.jpg',
    lockScreenWallpaper: '',
    hostname: { enabled: true, mode: 3, name: '${osShort}' },
    uacLevel: 2,
    driveLetterRestore: true,
    osUpdateHook: true,
    cleanupSetupDir: true,
  },
  securityAndTweaks: {},
  packs: {
    customPacks: [],
  },
  drivers: {
    injectToInstallWim: true,
    injectToBootWim: true,
    copyToIso: true,
    path: 'assets/drivers',
  },
  volumes: [{ ...DEFAULT_VOLUME }],
  output: {
    imageName: 'Windsys_${os}_${arch}_${editionShort}_${code}_${buildver}_${date(YYMMDD)}',
    iso: true,
    esd: true,
    wim: false,
    compress: 'max',
    threads: 'auto',
    isoLabel: '${osShort}_${arch}_${buildver}_${code}',
    optimizeWim: true,
  },
};

function isRecord(v: unknown): v is Record<string, unknown> {
  return Boolean(v) && typeof v === 'object' && !Array.isArray(v);
}

export interface MergeProfileOptions {
  eeaCountries?: readonly EeaCountryMeta[];
  eeaLinkedTweakIds?: readonly string[];
}

/**
 * Safely merges a partial or legacy YAML snapshot into a complete ProfileData object,
 * preventing undefined nested property crashes across Studio steps.
 */
export function mergeProfileWithDefaults(
  incoming: Partial<ProfileData> | null | undefined,
  fallback?: ProfileData | null,
  opts?: MergeProfileOptions
): ProfileData {
  const base: ProfileData = JSON.parse(JSON.stringify(fallback || DEFAULT_PROFILE_DATA));
  const raw: Record<string, unknown> = isRecord(incoming) ? incoming : {};

  const pickObj = <T extends Record<string, unknown>>(
    baseObj: T,
    patch: unknown
  ): T => (isRecord(patch) ? { ...baseObj, ...patch } : { ...baseObj });

  const deployPatch: Record<string, unknown> = isRecord(raw.deployUi) ? raw.deployUi : {};
  const hostnamePatch: Record<string, unknown> = isRecord(deployPatch.hostname) ? deployPatch.hostname : {};
  const outDatePatch = isRecord(deployPatch.outDate)
    ? (deployPatch.outDate as Partial<OutDateConfig>)
    : undefined;

  const rawVolumes = Array.isArray(raw.volumes) && raw.volumes.length > 0 ? raw.volumes : base.volumes;
  const safeVolumes: VolumeItem[] = rawVolumes.map((v, i) => {
    const obj: Record<string, unknown> = isRecord(v) ? v : {};
    return {
      ...obj,
      key: typeof obj.key === 'string' && obj.key.trim() ? obj.key : `Vol${i + 1}`,
      inherit: typeof obj.inherit === 'boolean' ? obj.inherit : i > 0,
      enableAdminUser: Boolean(obj.enableAdminUser),
      skipOobe: Boolean(obj.skipOobe),
      customUser: typeof obj.customUser === 'string' ? obj.customUser : '',
      adminGroup: Boolean(obj.adminGroup),
      nameTemplate:
        typeof obj.nameTemplate === 'string'
          ? obj.nameTemplate
          : DEFAULT_VOLUME.nameTemplate,
      descTemplate:
        typeof obj.descTemplate === 'string'
          ? obj.descTemplate
          : typeof obj.nameTemplate === 'string'
          ? obj.nameTemplate
          : DEFAULT_VOLUME.descTemplate,
    } as VolumeItem;
  });

  const packsPatch: Record<string, unknown> = isRecord(raw.packs) ? raw.packs : {};
  const mergedPacks: ProfileData['packs'] = { ...base.packs, ...packsPatch };
  if (!Array.isArray(mergedPacks.customPacks)) {
    mergedPacks.customPacks = [];
  }
  if ('packOrder' in packsPatch) {
    if (Array.isArray(packsPatch.packOrder)) {
      mergedPacks.packOrder = packsPatch.packOrder
        .map((x) => String(x || '').trim())
        .filter(Boolean);
    } else if (packsPatch.packOrder === undefined || packsPatch.packOrder === null) {
      delete mergedPacks.packOrder;
    }
  }
  const sanitizeOrderCustomize = (val: unknown): '' | 'BeforeTask' | 'AfterTask' => {
    const s = typeof val === 'string' ? val.trim() : '';
    return s === 'BeforeTask' || s === 'AfterTask' ? s : '';
  };
  if ('deployOrderCustomize' in packsPatch) {
    const depOrd = sanitizeOrderCustomize(packsPatch.deployOrderCustomize);
    if (depOrd) mergedPacks.deployOrderCustomize = depOrd;
    else delete mergedPacks.deployOrderCustomize;
  }
  if ('desktopOrderCustomize' in packsPatch) {
    const deskOrd = sanitizeOrderCustomize(packsPatch.desktopOrderCustomize);
    if (deskOrd) mergedPacks.desktopOrderCustomize = deskOrd;
    else delete mergedPacks.desktopOrderCustomize;
  }

  const appxPatch: Record<string, unknown> = isRecord(raw.appx) ? raw.appx : {};
  const mergedAppx: ProfileData['appx'] = {
    ...base.appx,
    ...appxPatch,
    strict: typeof appxPatch.strict === 'boolean' ? appxPatch.strict : Boolean(base.appx.strict),
    keepList: Array.isArray(appxPatch.keepList)
      ? appxPatch.keepList.map(String)
      : Array.isArray(base.appx.keepList)
      ? [...base.appx.keepList]
      : [],
    extraRemoveList: Array.isArray(appxPatch.extraRemoveList)
      ? appxPatch.extraRemoveList.map(String)
      : Array.isArray(base.appx.extraRemoveList)
      ? [...base.appx.extraRemoveList]
      : [],
  };

  const rawFeatures = pickObj(base.features, raw.features);
  const sudoLower = String(rawFeatures.builtinSudoMode || 'inline').trim().toLowerCase();
  const normalizedSudo =
    sudoLower === 'off'
      ? 'off'
      : sudoLower === 'newwindow'
      ? 'newWindow'
      : sudoLower === 'disableinput'
      ? 'disableInput'
      : 'inline';

  const activeEeaCodes =
    opts?.eeaCountries && opts.eeaCountries.length > 0
      ? new Set(opts.eeaCountries.map((c) => c.code.toUpperCase()))
      : EEA_COUNTRY_CODES;
  const incomingEea = isRecord(raw.eeaRegion)
    ? (raw.eeaRegion as Partial<ProfileData['eeaRegion']>)
    : null;
  const rawEea = pickObj(base.eeaRegion, raw.eeaRegion);
  const normalizedEeaMode =
    incomingEea && ('mode' in incomingEea || 'enabled' in incomingEea)
      ? resolveEeaMode(incomingEea)
      : resolveEeaMode(rawEea);
  const countryUpper = String(rawEea.country || 'IE').trim().toUpperCase();
  const normalizedCountry = activeEeaCodes.has(countryUpper) ? countryUpper : 'IE';
  const mergedTweaks = pickObj(
    base.securityAndTweaks as Record<string, boolean | string>,
    raw.securityAndTweaks
  );

  return {
    ...(raw as Record<string, unknown>),
    meta: pickObj(base.meta, raw.meta),
    source: pickObj(base.source, raw.source),
    bypass: pickObj(base.bypass, raw.bypass),
    features: { ...rawFeatures, builtinSudoMode: normalizedSudo },
    eeaRegion: {
      ...rawEea,
      mode: normalizedEeaMode,
      enabled: normalizedEeaMode === 'eea',
      country: normalizedCountry,
    },
    likeLtsc: pickObj(base.likeLtsc, raw.likeLtsc),
    appx: mergedAppx,
    deployUi: {
      ...pickObj(base.deployUi, deployPatch),
      hostname: {
        ...hostnamePatch,
        enabled:
          typeof hostnamePatch.enabled === 'boolean'
            ? hostnamePatch.enabled
            : Boolean(base.deployUi.hostname?.enabled),
        mode:
          typeof hostnamePatch.mode === 'number' && Number.isFinite(hostnamePatch.mode)
            ? hostnamePatch.mode
            : base.deployUi.hostname?.mode || 3,
        name:
          typeof hostnamePatch.name === 'string'
            ? hostnamePatch.name
            : base.deployUi.hostname?.name || '',
      },
      outDate: normalizeOutDateConfig(outDatePatch ?? base.deployUi.outDate),
    },
    securityAndTweaks: mergedTweaks,
    packs: mergedPacks,
    drivers: pickObj(base.drivers, raw.drivers),
    volumes: safeVolumes.length > 0 ? safeVolumes : [{ ...DEFAULT_VOLUME }],
    output: pickObj(base.output, raw.output),
  } as ProfileData;
}

function formatYamlScalar(val: unknown): string {
  if (val === null || val === undefined) return 'null';
  if (typeof val === 'boolean' || typeof val === 'number') return String(val);
  const str = String(val);
  if (str === '') return "''";
  const needsQuote =
    /^(true|false|null|~|yes|no|on|off)$/i.test(str) ||
    /^[-+]?(\d+(\.\d*)?|\.\d+)$/.test(str) ||
    /^\s|\s$/.test(str) ||
    /[:#{}[\],&*?|>!%@`'"\\\r\n]/.test(str);
  if (!needsQuote) return str;
  return JSON.stringify(str);
}

function serializeYamlValue(val: unknown, indent: number): string[] {
  const pad = ' '.repeat(indent);
  if (Array.isArray(val)) {
    if (val.length === 0) return [];
    const lines: string[] = [];
    for (const item of val) {
      if (isRecord(item)) {
        const entries = Object.entries(item).filter(([, v]) => v !== undefined);
        if (entries.length === 0) {
          lines.push(`${pad}- {}`);
        } else {
          entries.forEach(([k, v], idx) => {
            const prefix = idx === 0 ? `${pad}- ` : `${pad}  `;
            if (Array.isArray(v) || isRecord(v)) {
              const empty = Array.isArray(v) ? v.length === 0 : Object.keys(v).length === 0;
              if (empty) {
                lines.push(`${prefix}${k}: ${Array.isArray(v) ? '[]' : '{}'}`);
              } else {
                lines.push(`${prefix}${k}:`);
                lines.push(...serializeYamlValue(v, indent + 4));
              }
            } else {
              lines.push(`${prefix}${k}: ${formatYamlScalar(v)}`);
            }
          });
        }
      } else {
        lines.push(`${pad}- ${formatYamlScalar(item)}`);
      }
    }
    return lines;
  }
  if (isRecord(val)) {
    const lines: string[] = [];
    for (const [k, v] of Object.entries(val)) {
      if (v === undefined) continue;
      if (Array.isArray(v)) {
        if (v.length === 0) {
          lines.push(`${pad}${k}: []`);
        } else {
          lines.push(`${pad}${k}:`);
          lines.push(...serializeYamlValue(v, indent + 2));
        }
      } else if (isRecord(v)) {
        const subEntries = Object.entries(v).filter(([, sv]) => sv !== undefined);
        if (subEntries.length === 0) {
          lines.push(`${pad}${k}: {}`);
        } else {
          lines.push(`${pad}${k}:`);
          lines.push(...serializeYamlValue(v, indent + 2));
        }
      } else {
        lines.push(`${pad}${k}: ${formatYamlScalar(v)}`);
      }
    }
    return lines;
  }
  return [`${pad}${formatYamlScalar(val)}`];
}

export function isSafeProfileName(raw: string): boolean {
  const clean = raw.trim().replace(/\.yaml$/i, '');
  if (
    !clean ||
    clean === '.' ||
    clean.startsWith('.') ||
    clean.endsWith('.') ||
    clean.includes('..') ||
    !/^[A-Za-z0-9._-]+$/.test(clean)
  ) {
    return false;
  }
  const stem = clean.split('.')[0].toUpperCase();
  return !/^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/.test(stem);
}

export function serializeProfileYamlPreview(
  data: ProfileData,
  baseProfile?: string | null
): string {
  const header = baseProfile ? `# Windsys-Base-Profile: ${baseProfile}\n` : '';
  return header + serializeYamlValue(data, 0).join('\n') + '\n';
}

export function parseWindowsBuildNumber(buildVer?: string | null): number | null {
  const raw = String(buildVer || '').trim();
  if (!raw) return null;
  const m = raw.match(/^(\d{4,6})(?:\.\d+)?$/);
  if (!m) return null;
  const num = parseInt(m[1], 10);
  return Number.isFinite(num) && num >= 10000 ? num : null;
}

export function isWindows10Build(buildVer?: string | null): boolean {
  const num = parseWindowsBuildNumber(buildVer);
  return num !== null && num >= 10240 && num < 22000;
}

export function isTweakSupportedForBuild(
  minBuild: number | undefined,
  buildVer?: string | null
): boolean {
  if (!minBuild || minBuild <= 0) return true;
  const num = parseWindowsBuildNumber(buildVer);
  if (num === null) return true;
  return num >= minBuild;
}
