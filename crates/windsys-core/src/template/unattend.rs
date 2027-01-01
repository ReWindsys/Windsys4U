use crate::profiles::is_windows_reserved_device_name;
use crate::schema::{get_bool, get_str};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::Value;

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn validate_xml_well_formed(xml: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => return Ok(()),
            Err(e) => return Err(format!("Generated unattend.xml is invalid XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
}

pub fn render_unattend_xml(profile: &Value, volume: &Value) -> Result<String, String> {
    render_unattend_xml_for_arch(profile, volume, "X64")
}

pub fn render_unattend_xml_for_arch(
    profile: &Value,
    volume: &Value,
    arch: &str,
) -> Result<String, String> {
    let unattend_arch = match arch.trim().to_ascii_uppercase().as_str() {
        "ARM64" => "arm64",
        "X86" => "x86",
        _ => "amd64",
    };
    let org = xml_escape(get_str(profile, &["meta", "registeredOrganization"]));
    let owner = xml_escape(get_str(profile, &["meta", "registeredOwner"]));
    let tz = xml_escape(get_str(profile, &["meta", "timeZone"]));
    let wg = xml_escape(get_str(profile, &["meta", "workgroup"]));
    let skip_oobe = get_bool(volume, &["skipOobe"], false);

    let oobe_block = if skip_oobe {
        "            <OOBE>\r\n                <HideEULAPage>true</HideEULAPage>\r\n                <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>\r\n                <NetworkLocation>Work</NetworkLocation>\r\n                <ProtectYourPC>2</ProtectYourPC>\r\n                <SkipMachineOOBE>true</SkipMachineOOBE>\r\n                <SkipUserOOBE>true</SkipUserOOBE>\r\n            </OOBE>"
    } else {
        "            <OOBE>\r\n                <HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>\r\n                <NetworkLocation>Work</NetworkLocation>\r\n                <ProtectYourPC>2</ProtectYourPC>\r\n            </OOBE>"
    };

    let xml = format!(
        "<?xml version='1.0' encoding='utf-8'?>\r\n\
<unattend xmlns=\"urn:schemas-microsoft-com:unattend\">\r\n\
    <settings pass=\"specialize\">\r\n\
        <component name=\"Microsoft-Windows-Deployment\" processorArchitecture=\"{unattend_arch}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <RunSynchronous>\r\n\
                <RunSynchronousCommand wcm:action=\"add\">\r\n\
                    <Description>WTDR.InDeploy</Description>\r\n\
                    <Order>1</Order>\r\n\
                    <Path>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -Deploying</Path>\r\n\
                </RunSynchronousCommand>\r\n\
            </RunSynchronous>\r\n\
        </component>\r\n\
        <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"{unattend_arch}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <CopyProfile>true</CopyProfile>\r\n\
            <RegisteredOrganization>{org}</RegisteredOrganization>\r\n\
            <RegisteredOwner>{owner}</RegisteredOwner>\r\n\
            <TimeZone>{tz}</TimeZone>\r\n\
            <ComputerName>*</ComputerName>\r\n\
        </component>\r\n\
        <component name=\"Microsoft-Windows-UnattendedJoin\" processorArchitecture=\"{unattend_arch}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <Identification>\r\n\
                <JoinWorkgroup>{wg}</JoinWorkgroup>\r\n\
            </Identification>\r\n\
        </component>\r\n\
    </settings>\r\n\
    <settings pass=\"oobeSystem\">\r\n\
        <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"{unattend_arch}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n\
            <FirstLogonCommands>\r\n\
                <SynchronousCommand wcm:action=\"add\">\r\n\
                    <CommandLine>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -FirstLogon</CommandLine>\r\n\
                    <Description>WTDR.FirstLogon</Description>\r\n\
                    <Order>1</Order>\r\n\
                </SynchronousCommand>\r\n\
            </FirstLogonCommands>\r\n\
            <LogonCommands>\r\n\
                <AsynchronousCommand wcm:action=\"add\">\r\n\
                    <CommandLine>%SystemDrive%\\Windsys_Setup\\WTDR\\WTDR.exe -FirstDesktop</CommandLine>\r\n\
                    <Description>WTDR.FirstDesktop</Description>\r\n\
                    <Order>1</Order>\r\n\
                </AsynchronousCommand>\r\n\
            </LogonCommands>\r\n\
{oobe_block}\r\n\
            <RegisteredOrganization>{org}</RegisteredOrganization>\r\n\
            <RegisteredOwner>{owner}</RegisteredOwner>\r\n\
            <TimeZone>{tz}</TimeZone>\r\n\
        </component>\r\n\
    </settings>\r\n\
</unattend>\r\n"
    );
    validate_xml_well_formed(&xml)?;
    Ok(xml)
}

pub fn validate_volume_key(key: &str) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains("..")
        || trimmed.contains(['/', '\\', ':'])
        || is_windows_reserved_device_name(trimmed)
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!(
            "Invalid volume key '{key}': must be a safe ASCII identifier (A-Z, a-z, 0-9, ., _, -) without path separators or reserved device names."
        ));
    }
    Ok(())
}

pub fn render_oobe_xml(geo_id: u32) -> Result<String, String> {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n\
<FirstExperience>\r\n\
  <oobe>\r\n\
    <defaults>\r\n\
      <location>{geo_id}</location>\r\n\
    </defaults>\r\n\
  </oobe>\r\n\
</FirstExperience>\r\n"
    );
    validate_xml_well_formed(&xml)
        .map_err(|e| format!("Generated Oobe.xml is invalid XML: {e}"))?;
    Ok(xml)
}
