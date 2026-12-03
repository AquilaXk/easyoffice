// Read, write and round-trip status per format, summarized from docs/format-support.md.
// Only formats that document pins down are listed; the full tables live there.
import type { Text } from './nav';

export type SupportId = 'supported' | 'experimental' | 'partial' | 'none';

export type FormatRow = {
	name: string;
	read: SupportId;
	write: SupportId;
	roundTrip: SupportId;
	note: Text;
};

export const FORMAT_ROWS: FormatRow[] = [
	{ name: 'DOCX', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '서식, 표, 그림, 수식, 필드, 변경 추적까지 보존', en: 'Keeps formatting, tables, pictures, equations, fields and tracked changes' } },
	{ name: 'ODT', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '핵심 서식 왕복. 필드·책갈피·표 머리글 행은 쓰기 미지원', en: 'Core formatting round-trips. Fields, bookmarks and table header rows are not written' } },
	{ name: 'RTF', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '글자 서식, 줄 간격, 정렬, 제목, 목록 보존', en: 'Keeps character formatting, line spacing, alignment, headings and lists' } },
	{ name: '.pages', read: 'supported', write: 'experimental', roundTrip: 'experimental', note: { ko: '쓰기는 실험적. 원본 제자리 덮어쓰기 거부', en: 'Writing is experimental. Overwriting the original in place is refused' } },
	{ name: 'HWP', read: 'supported', write: 'supported', roundTrip: 'partial', note: { ko: '편집기가 열고 저장. 항목별 보존 범위는 편집기 엔진 몫', en: 'The editor opens and saves it. What is kept per item is up to the editor engine' } },
	{ name: 'HWPX', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '다단계 목록, 표 병합, 글자 서식 확장 보존', en: 'Keeps multilevel lists, merged cells and extended character formatting' } },
	{ name: 'XLSX', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '수식, 서식, 차트 10종, 피벗, 슬라이서, 스파크라인 보존', en: 'Keeps formulas, formatting, 10 chart types, pivots, slicers and sparklines' } },
	{ name: 'XLS', read: 'supported', write: 'supported', roundTrip: 'partial', note: { ko: '수식은 계산 값으로 저장. 차트·그림·메모·피벗은 저장하지 않고 개수를 알림', en: 'Formulas are stored as values. Charts, pictures, comments and pivots are not saved and are counted' } },
	{ name: 'ODS', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '서식, 스파크라인, 조건부 서식 보존. 차트·그림은 저장하지 않음', en: 'Keeps formatting, sparklines and conditional formatting. Charts and pictures are not saved' } },
	{ name: 'CSV · TSV', read: 'supported', write: 'supported', roundTrip: 'partial', note: { ko: '값만 남음. 첫 시트만 씀', en: 'Only values remain. Only the first sheet is written' } },
	{ name: 'PPTX · PPSX', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '개체, 전환 9종, 애니메이션, 발표자 노트, 유인물 머리글 보존', en: 'Keeps objects, 9 transitions, animation, speaker notes and handout headers' } },
	{ name: 'ODP', read: 'supported', write: 'supported', roundTrip: 'partial', note: { ko: '이동 경로·트리거·워드아트·수식은 쓰지 않고 저장 경고로 알림', en: 'Motion paths, triggers, WordArt and equations are not written and are reported as warnings' } },
	{ name: 'PDF', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: '원본 객체 보존. 암호화된 PDF는 편집 거부', en: 'Keeps the original objects. Encrypted PDFs are refused for editing' } },
	{ name: '.eobase', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: 'BASE 편집 패키지. 모델 전체 보존', en: 'BASE editing package. Keeps the whole model' } },
	{ name: '.eoboard', read: 'supported', write: 'supported', roundTrip: 'supported', note: { ko: 'BOARD 편집 패키지. 노드·연결선·스타일 보존', en: 'BOARD editing package. Keeps nodes, connectors and styles' } },
];
