// One source for the docs sidebar (astro.config.mjs), the header dropdowns and the landing page map.
// Korean is the root locale; English lives under /en.

export type Lang = 'ko' | 'en';
export type Text = Record<Lang, string>;
export type NavLink = { slug: string; label: Text; icon: string };
export type NavGroup = { label: Text; links: NavLink[] };

// 24x24 outline icons for the dropdown rows.
export const NAV: NavGroup[] = [
	{
		label: { ko: '시작하기', en: 'Getting Started' },
		links: [
			{ slug: 'getting-started/installation', label: { ko: '설치', en: 'Installation' }, icon: 'M4 15.5V19H20V15.5M12 4V14.5M8.5 11L12 14.5L15.5 11' },
			{ slug: 'getting-started/install-notes', label: { ko: '설치 유의사항', en: 'Install notes' }, icon: 'M12 3.5L19 6.5V12C19 16 16 19.5 12 20.5C8 19.5 5 16 5 12V6.5ZM12 8.5V13M12 15.5V16' },
		],
	},
	{
		label: { ko: '기능', en: 'Features' },
		links: [
			{ slug: 'features/overview', label: { ko: '기능 한눈에', en: 'At a glance' }, icon: 'M4 4.5H10.5V10.5H4ZM13.5 4.5H20V10.5H13.5ZM4 13.5H10.5V20H4ZM13.5 13.5H20V20H13.5Z' },
			{ slug: 'features/document', label: { ko: '문서', en: 'Document' }, icon: 'M7 4H17V20H7ZM9.5 8H14.5M9.5 11.5H14.5M9.5 15H12.5' },
			{ slug: 'features/hwp', label: { ko: '한글', en: 'Hangul (HWP)' }, icon: 'M4.5 5.5H19.5M4.5 10H13M4.5 14.5H19.5M4.5 19H13' },
			{ slug: 'features/sheet', label: { ko: '시트', en: 'Sheet' }, icon: 'M4 5H20V19H4ZM4 10H20M4 14.5H20M10 5V19' },
			{ slug: 'features/slide', label: { ko: '슬라이드', en: 'Slide' }, icon: 'M3.5 5H20.5V16H3.5ZM12 16V20M8.5 20H15.5' },
			{ slug: 'features/pdf', label: { ko: 'PDF', en: 'PDF' }, icon: 'M6.5 3.5H13.5L18 8V20.5H6.5ZM13.5 3.5V8H18M9 15.5H15M9 12.5H15' },
			{ slug: 'features/base-board', label: { ko: 'BASE · BOARD', en: 'BASE and BOARD' }, icon: 'M4 4.5H10.5V10.5H4ZM13.5 4.5H20V10.5H13.5ZM4 13.5H10.5V20H4ZM13.5 13.5H20V20H13.5Z' },
			{ slug: 'features/copilot', label: { ko: '코파일럿', en: 'Copilot' }, icon: 'M4.5 5.5H19.5V15.5H11L7 19V15.5H4.5Z' },
			{ slug: 'features/convert', label: { ko: '변환', en: 'Conversion' }, icon: 'M4.5 8H18.5M15.5 5L18.5 8L15.5 11M19.5 16H5.5M8.5 13L5.5 16L8.5 19' },
		],
	},
	{
		label: { ko: '참조', en: 'Reference' },
		links: [
			{ slug: 'reference/formats', label: { ko: '지원 포맷', en: 'Supported formats' }, icon: 'M3.5 5H20.5V19H3.5ZM3.5 10H20.5M9 10V19' },
			{ slug: 'reference/shortcuts', label: { ko: '단축키', en: 'Keyboard shortcuts' }, icon: 'M3.5 7H20.5V17H3.5ZM7 10.5H8M11.5 10.5H12.5M16 10.5H17M8 14H16' },
		],
	},
	{
		label: { ko: '프로젝트', en: 'Project' },
		links: [
			{ slug: 'project/privacy', label: { ko: '개인정보·오프라인', en: 'Privacy and offline' }, icon: 'M6.5 11H17.5V20H6.5ZM8.5 11V8A3.5 3.5 0 0 1 15.5 8V11' },
			{ slug: 'project/bug-reports', label: { ko: '문제 신고', en: 'Reporting issues' }, icon: 'M12 4L21 19.5H3ZM12 10V14.5M12 17V17.01' },
			{ slug: 'project/license', label: { ko: '라이선스·출처', en: 'License and credits' }, icon: 'M5 5.5C5 5.5 8 4.5 12 6.5C16 4.5 19 5.5 19 5.5V18.5C19 18.5 16 17.5 12 19.5C8 17.5 5 18.5 5 18.5ZM12 6.5V19.5' },
		],
	},
];

export const langOf = (locale: string | undefined): Lang => (locale === 'en' ? 'en' : 'ko');
