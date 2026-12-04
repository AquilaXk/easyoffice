// Project constants shared by the header, the landing page and the JSON-LD block.
export const GITHUB_URL = 'https://github.com/AquilaXk/easyoffice';
export const SPONSOR_URL = 'https://github.com/sponsors/AquilaXk';
export const RELEASES_URL = `${GITHUB_URL}/releases`;
export const DISCUSSIONS_URL = `${GITHUB_URL}/discussions`;

const LATEST = `${RELEASES_URL}/latest/download`;

// Release asset names carry no version, so these links stay valid for every release.
export const DOWNLOADS = {
	macosArm64: `${LATEST}/EasyOffice-macos-arm64.dmg`,
	macosX64: `${LATEST}/EasyOffice-macos-x64.dmg`,
	windowsX64: `${LATEST}/EasyOffice-windows-x64-setup.exe`,
	linuxDeb: `${LATEST}/EasyOffice-linux-x64.deb`,
	linuxRpm: `${LATEST}/EasyOffice-linux-x64.rpm`,
	linuxAppImage: `${LATEST}/EasyOffice-linux-x64.AppImage`,
	linuxArm64Deb: `${LATEST}/EasyOffice-linux-arm64.deb`,
	checksums: `${LATEST}/SHA256SUMS.txt`,
} as const;
