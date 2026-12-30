import test from 'node:test';
import assert from 'node:assert/strict';
import {
  EEA_LINKED_TWEAK_IDS,
  expandDateTemplate,
  isSafeProfileName,
  mergeProfileWithDefaults,
  normalizeOutDateConfig,
  serializeProfileYamlPreview,
  validateHostname,
  validateTargetReleaseVersion,
} from '../src/lib/validation.ts';
import type { ProfileData } from '../src/types.ts';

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
  assert.equal(merged.securityAndTweaks.customLinked, true);
  assert.equal(merged.futureFlag, 'stay');
});

test('mergeProfileWithDefaults aligns with pro-standard.yaml and preserves unknown & hidden fields', () => {
  const defaults = mergeProfileWithDefaults({});
  assert.equal(defaults.meta.registeredOrganization, 'Windsys');
  assert.equal(defaults.meta.registeredOwner, 'WindowsUser');
  assert.equal(defaults.deployUi.wallpaper, 'runtime/wtdr/Wallpaper.jpg');
  assert.deepEqual(defaults.deployUi.hostname, { enabled: true, mode: 3, name: 'W11' });
  assert.equal(defaults.drivers.injectToInstallWim, true);
  assert.equal(defaults.drivers.injectToBootWim, true);
  assert.equal(defaults.drivers.copyToIso, true);
  assert.equal(defaults.drivers.path, 'assets/drivers');
  assert.equal(defaults.output.esd, true);
  assert.equal(defaults.output.imageName, 'Windsys_Win11_X64_Pro_${code}_${buildver}_${date(YYMMDD)}');
  assert.equal(defaults.output.isoLabel, 'W11_X64_${buildver}_${code}');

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
  for (const id of EEA_LINKED_TWEAK_IDS) {
    assert.equal(m.securityAndTweaks[id], true);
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
