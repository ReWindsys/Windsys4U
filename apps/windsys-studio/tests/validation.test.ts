import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  EEA_LINKED_TWEAK_IDS,
  expandDateTemplate,
  isSafeProfileName,
  isTweakSupportedForBuild,
  isWindows10Build,
  mergeProfileWithDefaults,
  normalizeOutDateConfig,
  parseWindowsBuildNumber,
  resolveEditionShort,
  resolveEeaMode,
  resolveSourceTemplateVars,
  serializeProfileYamlPreview,
  validateHostname,
  validateTargetReleaseVersion,
} from '../src/lib/validation.ts';
import type { ProfileData } from '../src/types.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..', '..');

function extractYamlSection(yamlText: string, section: string): string {
  const re = new RegExp(`^${section}:[ \\t]*\\r?\\n((?:(?:[ \\t]+[^\\r\\n]*|[ \\t]*)?\\r?\\n)*)`, 'm');
  const m = (yamlText + '\n').match(re);
  return m ? m[1] : '';
}

function parseYamlScalar(raw: string): string | boolean | number {
  const t = raw.trim();
  if ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'"))) {
    return t.slice(1, -1);
  }
  if (t === 'true') return true;
  if (t === 'false') return false;
  if (/^-?\d+$/.test(t)) return Number(t);
  return t;
}

function parseFlatSection(yamlText: string, section: string): Record<string, string | boolean | number> {
  const body = extractYamlSection(yamlText, section);
  const out: Record<string, string | boolean | number> = {};
  for (const line of body.split(/\r?\n/)) {
    const m = line.match(/^  ([A-Za-z0-9_]+):[ \t]+(.+)$/);
    if (m) out[m[1]] = parseYamlScalar(m[2]);
  }
  return out;
}

test('validateHostname enforces modes 1, 2, 3 and NetBIOS rules', () => {
  assert.equal(validateHostname(false, 1, '!!!').valid, true);
  assert.equal(validateHostname(true, 2, '').valid, true);

  assert.equal(validateHostname(true, 1, 'WIN11-PRO').valid, true);
  assert.equal(validateHostname(true, 1, '').valid, false);
  assert.equal(validateHostname(true, 1, '12345').valid, false);
  assert.equal(validateHostname(true, 1, '-BAD').valid, false);
  assert.equal(validateHostname(true, 1, 'BAD-').valid, false);
  assert.equal(validateHostname(true, 1, 'WIN_11').valid, false);
  assert.equal(validateHostname(true, 1, 'A'.repeat(16)).valid, false);

  assert.equal(validateHostname(true, 3, 'W11').valid, true);
  assert.equal(validateHostname(true, 3, 'ABCDEFG').valid, true);
  assert.equal(validateHostname(true, 3, 'ABCDEFGH').valid, false);
});

test('validateTargetReleaseVersion normalizes and rejects invalid formats', () => {
  assert.deepEqual(validateTargetReleaseVersion(true, '24h2'), {
    valid: true,
    normalized: '24H2',
  });
  assert.equal(validateTargetReleaseVersion(true, '').valid, true);
  assert.equal(validateTargetReleaseVersion(false, 'invalid').valid, true);
  assert.equal(validateTargetReleaseVersion(true, '24H3').valid, false);
  assert.equal(validateTargetReleaseVersion(true, 'Win11').valid, false);
});

test('expandDateTemplate expands date tokens and workflow vars', () => {
  const fixed = new Date(2026, 11, 30, 9, 5, 7);
  assert.equal(
    expandDateTemplate('W11_${code}_${date(YYYY-MM-DD)}_${date(YYMMDD)}_${date(HHmmss)}', { code: 'STD' }, fixed),
    'W11_STD_2026-12-30_261230_090507'
  );
});

test('isSafeProfileName rejects traversal and Windows reserved names', () => {
  assert.equal(isSafeProfileName('pro-standard-261230'), true);
  assert.equal(isSafeProfileName('my.branch_v1.yaml'), true);
  for (const bad of ['', '.', '..', '.hidden', 'end.', 'CON', 'nul.yaml', 'COM1', 'a/b', '中文']) {
    assert.equal(isSafeProfileName(bad), false, `expected '${bad}' to be rejected`);
  }
});

test('non-destructive EEA locking preserves underlying tweak values across reload and disable', () => {
  const initial = mergeProfileWithDefaults({
    eeaRegion: { enabled: true, country: 'DE', syncUserGeo: true, uninstallEdge: false },
    securityAndTweaks: {
      disableWindowsBackup: false,
      disableScoobe: false,
      disableLockScreenWidgets: true,
    },
  } as Partial<ProfileData>);
  // Simulate restart/reload while EEA is enabled
  const reloaded = mergeProfileWithDefaults(initial);
  assert.equal(reloaded.eeaRegion.enabled, true);
  assert.equal(reloaded.securityAndTweaks.disableWindowsBackup, false);
  assert.equal(reloaded.securityAndTweaks.disableScoobe, false);
  assert.equal(reloaded.securityAndTweaks.disableLockScreenWidgets, true);
  // Disable EEA: original underlying values remain intact
  const disabled = mergeProfileWithDefaults({
    ...reloaded,
    eeaRegion: { ...reloaded.eeaRegion, enabled: false },
  });
  assert.equal(disabled.securityAndTweaks.disableWindowsBackup, false);
  assert.equal(disabled.securityAndTweaks.disableScoobe, false);
  assert.equal(disabled.securityAndTweaks.disableLockScreenWidgets, true);
});

test('normalizeOutDateConfig supplies defaults and preserves unknown keys', () => {
  const raw = {
    mode: 'fixed_date' as const,
    expireDays: 90,
    futureOutDateFlag: 'keep-me',
  };
  const norm = normalizeOutDateConfig(raw) as unknown as Record<string, unknown>;
  assert.equal(norm.mode, 'fixed_date');
  assert.equal(norm.expireDays, 90);
  assert.equal(norm.title, '系统镜像版本提醒');
  assert.equal(norm.futureOutDateFlag, 'keep-me');
});

test('mergeProfileWithDefaults respects backend defaultProfile and EEA SSOT overrides', () => {
  const customDefault = mergeProfileWithDefaults({
    meta: { code: 'ServerDef', registeredOrganization: 'OrgFromRust' } as ProfileData['meta'],
  });
  const merged = mergeProfileWithDefaults(
    {
      futureFlag: 'stay',
      eeaRegion: { enabled: true, country: 'xx', syncUserGeo: false, uninstallEdge: false },
      securityAndTweaks: { customLinked: false },
    } as Partial<ProfileData>,
    customDefault,
    {
      eeaCountries: [{ code: 'DE', geoId: 94, zhName: '德国', enName: 'Germany', group: 'eu' }],
      eeaLinkedTweakIds: ['customLinked'],
    }
  ) as ProfileData & { futureFlag?: string };
  assert.equal(merged.meta.registeredOrganization, 'OrgFromRust');
  assert.equal(merged.eeaRegion.country, 'IE');
  // Non-destructive EEA locking: underlying user tweak value is preserved when EEA is enabled
  assert.equal(merged.securityAndTweaks.customLinked, false);
  assert.equal(merged.futureFlag, 'stay');
});

test('mergeProfileWithDefaults aligns with pro-standard.yaml and preserves unknown & hidden fields', () => {
  const defaults = mergeProfileWithDefaults({});
  assert.equal(defaults.meta.registeredOrganization, 'Windsys');
  assert.equal(defaults.meta.registeredOwner, 'WindowsUser');
  assert.equal(defaults.deployUi.wallpaper, 'runtime/wtdr/Wallpaper.jpg');
  assert.deepEqual(defaults.deployUi.hostname, { enabled: true, mode: 3, name: '${osShort}' });
  assert.equal(defaults.drivers.injectToInstallWim, true);
  assert.equal(defaults.drivers.injectToBootWim, true);
  assert.equal(defaults.drivers.copyToIso, true);
  assert.equal(defaults.drivers.path, 'assets/drivers');
  assert.equal(defaults.output.esd, true);
  assert.equal(defaults.output.imageName, 'Windsys_${os}_${arch}_${editionShort}_${code}_${buildver}_${date(YYMMDD)}');
  assert.equal(defaults.output.isoLabel, '${osShort}_${arch}_${buildver}_${code}');

  const legacy = {
    futureRoot: { keep: 123 },
    meta: {
      code: 'Legacy',
      registeredOwner: 'CustomOwner',
      timeZone: 'UTC',
      workgroup: 'CORP',
      futureMeta: 'yes',
    },
    appx: { strict: true, keepList: ['Microsoft.WindowsStore'] },
    eeaRegion: { enabled: true, country: 'se', syncUserGeo: true, uninstallEdge: false },
    deployUi: {
      wtdrTakeover: false,
      hostname: { enabled: true, mode: 1, name: 'HOST1', futureHostKey: true },
      outDate: { mode: 'days_after_build', futureOutDate: 'kept' },
    },
    packs: {
      packOrder: ['vcredist', '7zip'],
      deployOrderCustomize: 'BeforeTask',
      desktopOrderCustomize: 'AfterTask',
      unknownPackKey: 'stay',
    },
    volumes: [
      {
        key: 'Admin',
        inherit: false,
        enableAdminUser: true,
        skipOobe: true,
        customUser: 'Ops',
        adminGroup: true,
        nameTemplate: 'Name A',
        descTemplate: 'Desc Custom B',
        futureVolKey: 'vol-kept',
      },
    ],
    output: { optimizeWim: false, futureOut: true },
  } as unknown as Partial<ProfileData>;

  const merged = mergeProfileWithDefaults(legacy);
  const m = merged as unknown as {
    futureRoot: { keep: number };
    meta: Record<string, unknown>;
    appx: { strict: boolean };
    eeaRegion: { country: string };
    securityAndTweaks: Record<string, unknown>;
    deployUi: { wtdrTakeover: boolean; hostname: Record<string, unknown>; outDate: Record<string, unknown> };
    packs: Record<string, unknown>;
    volumes: Array<Record<string, unknown>>;
    output: Record<string, unknown>;
  };
  assert.equal(m.futureRoot.keep, 123);
  assert.equal(m.meta.registeredOwner, 'CustomOwner');
  assert.equal(m.meta.timeZone, 'UTC');
  assert.equal(m.meta.workgroup, 'CORP');
  assert.equal(m.meta.futureMeta, 'yes');
  assert.equal(m.appx.strict, true);
  assert.equal(m.eeaRegion.country, 'SE');
  // Non-destructive EEA locking: mergeProfileWithDefaults does NOT overwrite underlying tweak values
  for (const id of EEA_LINKED_TWEAK_IDS) {
    assert.equal(m.securityAndTweaks[id], undefined);
  }
  assert.equal(m.deployUi.wtdrTakeover, false);
  assert.equal(m.deployUi.hostname.futureHostKey, true);
  assert.equal(m.deployUi.outDate.futureOutDate, 'kept');
  assert.deepEqual(m.packs.packOrder, ['vcredist', '7zip']);
  assert.equal(m.packs.deployOrderCustomize, 'BeforeTask');
  assert.equal(m.packs.desktopOrderCustomize, 'AfterTask');
  assert.equal(m.packs.unknownPackKey, 'stay');
  assert.equal(m.volumes[0].customUser, 'Ops');
  assert.equal(m.volumes[0].adminGroup, true);
  assert.equal(m.volumes[0].descTemplate, 'Desc Custom B');
  assert.equal(m.volumes[0].futureVolKey, 'vol-kept');
  assert.equal(m.output.optimizeWim, false);
  assert.equal(m.output.futureOut, true);

  // Preserves fallback packs.packOrder when incoming patch omits it
  const withFallback = mergeProfileWithDefaults(
    { packs: { customPacks: [] } },
    merged
  );
  assert.deepEqual(withFallback.packs.packOrder, ['vcredist', '7zip']);
  assert.equal(withFallback.packs.deployOrderCustomize, 'BeforeTask');
});

test('serializeProfileYamlPreview preserves header, hidden fields and unknown keys', () => {
  const merged = mergeProfileWithDefaults({
    futureTop: 'preserved',
    appx: { strict: true },
    volumes: [
      {
        key: 'Admin',
        inherit: false,
        enableAdminUser: true,
        skipOobe: true,
        customUser: 'Ops',
        adminGroup: true,
        nameTemplate: 'Name A',
        descTemplate: 'Desc B',
      },
    ],
  } as unknown as Partial<ProfileData>);

  const yaml = serializeProfileYamlPreview(merged, 'pro-standard');
  assert.ok(yaml.startsWith('# Windsys-Base-Profile: pro-standard\n'));
  assert.ok(yaml.includes('futureTop: preserved'));
  assert.ok(yaml.includes('strict: true'));
  assert.ok(yaml.includes('descTemplate: Desc B'));
});

test('mergeProfileWithDefaults matches real profiles/pro-standard.yaml with zero scalar drift', () => {
  const stdYaml = fs.readFileSync(path.join(REPO_ROOT, 'profiles', 'pro-standard.yaml'), 'utf8');
  const defaults = mergeProfileWithDefaults({});

  for (const section of ['meta', 'source', 'bypass', 'features', 'eeaRegion', 'likeLtsc', 'drivers', 'output'] as const) {
    const expected = parseFlatSection(stdYaml, section);
    const actual = defaults[section] as unknown as Record<string, unknown>;
    for (const [k, v] of Object.entries(expected)) {
      assert.deepEqual(actual[k], v, `pro-standard.yaml drift at ${section}.${k}`);
    }
  }

  const deployFlat = parseFlatSection(stdYaml, 'deployUi');
  for (const [k, v] of Object.entries(deployFlat)) {
    assert.deepEqual((defaults.deployUi as unknown as Record<string, unknown>)[k], v, `pro-standard.yaml drift at deployUi.${k}`);
  }
});

test('round-trips M-ALL-ON, M-ALL-OFF, all enums, hidden and unknown fields losslessly', () => {
  const tweaksYaml = fs.readFileSync(path.join(REPO_ROOT, 'catalog', 'tweaks-catalog.yaml'), 'utf8');
  const blocks = tweaksYaml.split(/^  - id:\s*/m).slice(1);
  const allOnTweaks: Record<string, boolean | string> = {};
  const allOffTweaks: Record<string, boolean | string> = {};

  for (const b of blocks) {
    const id = b.split(/\r?\n/)[0].trim();
    const type = b.match(/^\s*type:\s*(\S+)/m)?.[1];
    const defVal = b.match(/^\s*defaultValue:\s*(\S+)/m)?.[1] ?? '';
    if (type === 'bool') {
      allOnTweaks[id] = true;
      allOffTweaks[id] = false;
    } else if (type === 'enum') {
      allOnTweaks[id] = defVal;
      allOffTweaks[id] = defVal;
    }
  }
  assert.equal(Object.keys(allOnTweaks).length, 74);
  assert.equal('defender' in allOnTweaks, false);
  assert.equal(allOnTweaks.disablePca, true);

  const enumCombos: Array<Partial<ProfileData>> = [
    { features: { removeRecall: true, builtinSudoMode: 'inline' }, securityAndTweaks: { ...allOnTweaks, defender: 'disabled', firewall: 'disabled_profiles', smartScreen: 'disabled', powerPlan: 'auto', taskbarAlign: 'default', taskbarSearchMode: 'iconOnly', taskbarCombine: 'default' } },
    { features: { removeRecall: true, builtinSudoMode: 'newWindow' }, securityAndTweaks: { ...allOnTweaks, firewall: 'enabled', smartScreen: 'enabled', powerPlan: 'ultimate', taskbarAlign: 'left', taskbarSearchMode: 'bar', taskbarCombine: 'never' } },
    { features: { removeRecall: false, builtinSudoMode: 'disableInput' }, securityAndTweaks: { ...allOffTweaks, firewall: 'enabled', smartScreen: 'enabled', powerPlan: 'balanced', taskbarAlign: 'center', taskbarSearchMode: 'hide', taskbarCombine: 'whenFull' } },
    { features: { removeRecall: false, builtinSudoMode: 'off' }, securityAndTweaks: { ...allOffTweaks, taskbarSearchMode: 'iconAndLabel', taskbarCombine: 'always' } },
  ];

  for (const [i, combo] of enumCombos.entries()) {
    const merged = mergeProfileWithDefaults({
      ...combo,
      futureMarker: `case-${i}`,
      deployUi: {
        wtdrTakeover: i % 2 === 0,
        wshub: i % 2 === 0,
        outDateWarning: i % 2 === 0,
        outDate: {
          mode: i % 2 === 0 ? 'fixed_date' : 'days_after_build',
          expireDays: 90,
          fixedDate: '2020-01-01',
          title: 'T',
          message: 'M',
          actionUrl: '',
          actionButtonText: 'B',
          countdownSeconds: 5,
        },
        oobeBlackTheme: i % 2 === 0,
        wallpaper: '',
        hostname: { enabled: i !== 3, mode: (i % 3) + 1, name: i % 3 === 1 ? '' : 'WIN11' },
        uacLevel: i + 1,
        driveLetterRestore: i % 2 === 0,
        osUpdateHook: i % 2 === 0,
        cleanupSetupDir: i % 2 === 0,
      },
      packs: {
        vcredist: { enabled: true, mode: i % 2 === 0 ? 'full_aio' : 'modern_only' },
        deployOrderCustomize: i === 0 ? 'BeforeTask' : i === 1 ? 'AfterTask' : '',
        desktopOrderCustomize: i === 0 ? 'AfterTask' : i === 1 ? 'BeforeTask' : '',
        customPacks: [],
      },
      output: {
        imageName: 'TestImg',
        iso: true,
        esd: i % 2 === 0,
        wim: i % 2 === 1,
        compress: i === 0 ? 'max' : i === 1 ? 'fast' : 'none',
        threads: i === 0 ? 'auto' : 10,
        isoLabel: 'TEST',
        optimizeWim: i % 2 === 0,
      },
    } as Partial<ProfileData>);

    assert.equal(merged.features.builtinSudoMode, combo.features!.builtinSudoMode);
    assert.equal(merged.deployUi.wtdrTakeover, i % 2 === 0);
    assert.equal(merged.output.compress, i === 0 ? 'max' : i === 1 ? 'fast' : 'none');
    assert.equal(merged.output.threads, i === 0 ? 'auto' : 10);
    const yaml = serializeProfileYamlPreview(merged);
    assert.ok(yaml.includes(`futureMarker: case-${i}`));
    const sudo = combo.features!.builtinSudoMode;
    assert.ok(
      yaml.includes(`builtinSudoMode: ${sudo}`) || yaml.includes(`builtinSudoMode: "${sudo}"`),
      `expected builtinSudoMode '${sudo}' in YAML preview`
    );
  }
});

test('resolveEeaMode handles 3-state mode and legacy YAML compatibility', () => {
  // Legacy without mode: enabled=false ignores stray uninstallEdge=true
  assert.equal(resolveEeaMode({ enabled: false, uninstallEdge: true }), 'off');
  assert.equal(resolveEeaMode({ enabled: true, uninstallEdge: false }), 'eea');
  assert.equal(resolveEeaMode({ mode: 'edge_only', enabled: false }), 'edge_only');
  assert.equal(resolveEeaMode({ mode: 'off', enabled: true }), 'off');
  assert.equal(resolveEeaMode(undefined), 'off');

  const mergedEo = mergeProfileWithDefaults({
    eeaRegion: { mode: 'edge_only', enabled: true, country: 'DE', syncUserGeo: true, uninstallEdge: false },
    securityAndTweaks: { defender: 'disabled' },
  } as Partial<ProfileData>);
  assert.equal(mergedEo.eeaRegion.mode, 'edge_only');
  assert.equal(mergedEo.eeaRegion.enabled, false);
  // Preserves legacy defender key harmlessly in YAML (engine ignores as no-op)
  assert.equal(mergedEo.securityAndTweaks.defender, 'disabled');
});

test('parseWindowsBuildNumber, isWindows10Build, and isTweakSupportedForBuild detect Win10 vs Win11', () => {
  assert.equal(parseWindowsBuildNumber('19045.5247'), 19045);
  assert.equal(parseWindowsBuildNumber('22000.1'), 22000);
  assert.equal(parseWindowsBuildNumber('26300.10253'), 26300);
  assert.equal(parseWindowsBuildNumber(''), null);
  assert.equal(parseWindowsBuildNumber(null), null);
  assert.equal(parseWindowsBuildNumber('unknown'), null);

  assert.equal(isWindows10Build('19045.5247'), true);
  assert.equal(isWindows10Build('10240.16384'), true);
  assert.equal(isWindows10Build('22000.1'), false);
  assert.equal(isWindows10Build('26300.10253'), false);
  assert.equal(isWindows10Build(''), false);

  assert.equal(isTweakSupportedForBuild(22000, '19045.5247'), false);
  assert.equal(isTweakSupportedForBuild(22000, '22000.1'), true);
  assert.equal(isTweakSupportedForBuild(22000, '26300.10253'), true);
  assert.equal(isTweakSupportedForBuild(22000, ''), true);
  assert.equal(isTweakSupportedForBuild(undefined, '19045.5247'), true);
});

test('resolveSourceTemplateVars and validateHostname expand dynamic OS, arch, and edition tokens', () => {
  assert.equal(resolveEditionShort('Professional'), 'Pro');
  assert.equal(resolveEditionShort('Core'), 'Home');
  assert.equal(resolveEditionShort('EnterpriseS'), 'LTSC');
  assert.equal(resolveEditionShort('IoTEnterpriseS'), 'IoTLTSC');

  const w10Vars = resolveSourceTemplateVars(
    { buildVer: '19045.7943', arch: 'x64', selectedEdition: 'Professional' },
    { meta: { code: 'Standard', version: '270101', website: '', registeredOrganization: 'W', registeredOwner: 'U', timeZone: 'UTC', workgroup: 'WG' } }
  );
  assert.equal(w10Vars.os, 'Win10');
  assert.equal(w10Vars.osShort, 'W10');
  assert.equal(w10Vars.arch, 'X64');
  assert.equal(w10Vars.editionShort, 'Pro');
  assert.equal(w10Vars.buildver, '19045.7943');

  const h10 = validateHostname(true, 3, '${osShort}', w10Vars);
  assert.equal(h10.valid, true);
  assert.equal(h10.resolvedName, 'W10');
  assert.ok(h10.preview.startsWith('W10-'));

  const h10l = validateHostname(true, 3, '${osShort}L', w10Vars);
  assert.equal(h10l.valid, true);
  assert.equal(h10l.resolvedName, 'W10L');

  const armVars = resolveSourceTemplateVars(
    { buildVer: '26100.1', arch: 'arm64', selectedEdition: 'Core' },
    null
  );
  assert.equal(armVars.os, 'Win11');
  assert.equal(armVars.osShort, 'W11');
  assert.equal(armVars.arch, 'ARM64');
  assert.equal(armVars.editionShort, 'Home');

  const hDefault = validateHostname(true, 3, '${osShort}');
  assert.equal(hDefault.valid, true);
  assert.equal(hDefault.resolvedName, 'W11');
});
