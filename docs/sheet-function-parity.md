# 시트 함수 비교와 구현 현황 (PD-270 · PD-413)

기준 앱의 함수 사전순 문서 목록과 우리 엔진, 참조 엔진 셋(A: Rust, B: TypeScript, C: JavaScript)을 이름 기준으로 맞춘 표다. `PD-270`·`PD-271` 당시의 이식 코드와 `FORECAST.ETS` 최적화기는 `PD-407`·`PD-412`·`PD-413`에서 공식 표준(`OASIS OpenFormula 1.3`, `ECMA-376`) 및 수치 해석 규격 기반 클린룸 구현으로 전면 교체하고 해당 외부 고지를 `THIRD_PARTY_NOTICES.md`에서 제거했다. 아래 표의 참조 A·B·C 열은 함수 피복률 비교 이력용으로 남긴다. 목록은 2026-11-20 기준이고 "있음"은 이름을 부르면 `#NAME?`이 아닌 값이 나오는 것을 뜻한다(등록 여부가 아니라 실제 호출로 확인).

## 요약

- 기준 목록 521개 중 우리 엔진은 **506개**(PD-270 전 480개, PD-271 전 494개, PD-272 전 501개, PD-320 전 505개), 없는 것은 **15개**(전 41개, PD-271 전 27개, PD-272 전 20개, PD-320 전 16개)다. 이름은 인식하고 문서의 오류 값만 돌려주는 `WEBSERVICE`·`RTD`·`IMAGE`·`CALL`·`REGISTER.ID`·`STOCKHISTORY`는 없는 쪽으로 센다. 기준 목록에 없는 우리 함수는 6개다(`AVERAGE.WEIGHTED`, `IMCOTH`, `IMLOG`, `IMTANH`, `MARGINOFERROR`, `ROUNDBANK`).
- 참조 엔진: A 496개, B 497개, C 403개가 기준 목록에 든다.
- 없는 15개 가운데 참조 엔진 어느 쪽에도 없는 것은 14개다. `IMAGE`만 참조 B에 이름이 있다. 참조 A·B의 표에서 `FORECAST.ETS` 계열과 `GROUPBY`·`GETPIVOTDATA`·`IMAGE`의 O는 이름이 있다는 뜻이고 몸체가 없는 것이 많다(`FORECAST.ETS` 계열은 A·B 모두 `#N/IMPL!`나 빈 클래스, 우리는 PD-273 클린룸 구현).

## 범주별 수

| 범주 | 기준 | 우리 | 없음 | 참조 A | 참조 B | 참조 C |
|---|---:|---:|---:|---:|---:|---:|
| 통계 | 111 | 111 | 0 | 111 | 107 | 104 |
| 수학·삼각 | 80 | 80 | 0 | 79 | 80 | 74 |
| 재무 | 55 | 55 | 0 | 55 | 55 | 33 |
| 공학 | 54 | 54 | 0 | 54 | 54 | 52 |
| 텍스트 | 50 | 48 | 2 | 44 | 46 | 28 |
| 호환성 | 40 | 40 | 0 | 40 | 40 | 30 |
| 조회·참조 | 40 | 38 | 2 | 35 | 37 | 20 |
| 날짜·시간 | 25 | 25 | 0 | 25 | 25 | 25 |
| 정보 | 22 | 21 | 1 | 21 | 19 | 14 |
| 논리 | 19 | 19 | 0 | 19 | 19 | 11 |
| 데이터베이스 | 12 | 12 | 0 | 12 | 12 | 12 |
| 큐브 | 7 | 0 | 7 | 0 | 0 | 0 |
| 추가 기능·자동화 | 3 | 1 | 2 | 0 | 1 | 0 |
| 웹 | 3 | 2 | 1 | 1 | 2 | 0 |

## 없는 함수 15개

| 범주 | 함수 | 참조 | 사정 |
|---|---|---|---|
| 텍스트 | `DETECTLANGUAGE` | - | 온라인 번역 서비스. 대상 아님. |
| 텍스트 | `TRANSLATE` | - | 위와 같다. |
| 조회·참조 | `IMAGE` | B | 셀 안 그림. 그림 주소를 받아야 해서 신뢰할 수 없는 문서가 네트워크에 닿는다. 대상 아님. 이름은 알고 `#BLOCKED!`(문서, PD-318)를 돌려준다. |
| 조회·참조 | `RTD` | - | 실시간 데이터 서버. 외부 연결이라 대상 아님. 이름은 알고 `#N/A`(문서)를 돌려준다. |
| 정보 | `STOCKHISTORY` | - | 온라인 시세. 대상 아님. 이름은 알고 `#CONNECT!`(문서, PD-318)를 돌려준다. |
| 큐브 | `CUBEKPIMEMBER` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBEMEMBER` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBEMEMBERPROPERTY` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBERANKEDMEMBER` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBESET` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBESETCOUNT` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 큐브 | `CUBEVALUE` | - | 큐브(OLAP) 연결이 필요하다. 대상 아님. |
| 추가 기능·자동화 | `CALL` | - | 외부 라이브러리 호출. 대상 아님. 이름은 알고 `#BLOCKED!`(문서, PD-318)를 돌려준다. |
| 추가 기능·자동화 | `REGISTER.ID` | - | 위와 같다. 이름은 알고 `#BLOCKED!`(문서, PD-318)를 돌려준다. |
| 웹 | `WEBSERVICE` | - | 네트워크 호출. 신뢰할 수 없는 문서에서 열면 안 되므로 대상 아님. 이름은 알고 `#VALUE!`(문서)를 돌려준다. |

## PD-270에서 추가한 함수 14개 (PD-413 클린룸 전환)

초기에는 참조 A에서 이식했으나 `PD-413`에서 모든 함수와 적합성 시험을 `OASIS OpenFormula 1.3`·`ECMA-376` 기반 클린룸 구현으로 전면 교체했다. 아래는 상한과 명세 기준 동작 요약이다.

| 범주 | 함수 | 위치 | 다르게 한 점 |
|---|---|---|---|
| 텍스트 | `TEXTSPLIT`, `ARRAYTOTEXT` | `functions_text_split.rs` | 대소문자 접기를 `char` 단위로 해 바이트 위치 어긋남을 없앴다. 구분자 수 × 글자 수 400만 회, 결과 글자 32,767자 상한(Fail-Closed). |
| 텍스트 | `REGEXTEST`, `REGEXEXTRACT`, `REGEXREPLACE` | `functions_regex.rs` | 패턴 길이 4,096바이트, 프로그램 크기·DFA 캐시 1 MiB, 중첩 64 상한(넘으면 `#VALUE!`). 반환 형식 0은 첫 일치 전체(참조 A는 첫 그룹), 형식 2·대소문자 인수·`REGEXREPLACE` 횟수 인수는 문서에 맞춰 더했다. |
| 조회·참조 | `TRIMRANGE` | `functions_array_shape.rs`, `trim_bounds.rs` | 실제 시트 참조는 색인으로 사용 범위 끝을 먼저 잘라낸 뒤 결과 크기만 배열 예산에 건다. |
| 정보 | `ISREF`, `SHEET`, `SHEETS`, `CELL`, `INFO` | `functions_info_ref.rs`, `cell_info_meta.rs` | 참조 판정은 이 엔진이 참조로 푸는 식(`OFFSET`·`INDIRECT`·`INDEX`·`CHOOSE`·이름)이다. `CELL`(`format`·`width`·`color`·`parentheses`·`prefix`·`protect`·`filename`·다른 시트 `address`)과 `INFO`(`release`·`osversion`·`directory`·`origin`)는 `WorkbookMeta`·`SheetCellMeta` 평가 맥락으로 계산하며 `timezone`/`timezones`만 `#N/A`다(PD-331). |
| 수학 | `PERCENTOF`, `ISO.CEILING` | `functions_math.rs`, `functions_math_trig.rs` | `ISO.CEILING`은 `CEILING.PRECISE`와 같은 길이다. |
| 재무 | `AMORDEGRC` | `functions_depr.rs` | 일수 계산은 이 엔진의 기준별 일수 함수를 쓴다. 문서 예제 776과 일치. |

정규식 함수는 엔진 크레이트 외부 의존 0 규칙(PD-053)이 QA 결정으로 폐지되어(PD-269) `regex` 크레이트로 옮겼다.

## PD-271에서 더한 함수 7개와 이름만 아는 3개 (PD-413 클린룸 전환)

`BAHTTEXT`·`EUROCONVERT`·`JIS`도 `PD-413`에서 태국 왕립학회 표기 규범·`EC Council Regulation 2866/98`·전각/반각 LUT 기반 클린룸 구현으로 교체했다. 줄 수는 `PD-271` 도입 시점 기준 참고치다.

| 범주 | 함수 | 위치 | 구현 기준 | 줄 | 다르게 한 점 |
|---|---|---|---|---|---|
| 텍스트 | `BAHTTEXT`, `EUROCONVERT` | `functions_text_locale.rs` | 클린룸(태국 왕립학회 표기 규범·`EC Council Regulation 2866/98`, `PD-413`) | 296 | `BAHTTEXT`는 두 자리 반올림에서 satang을 구하고 100이면 바트로 올린다. 10^15 이상은 `#VALUE!`. `EUROCONVERT`는 고정 14개 유로 통화 삼각 환산과 계산 정밀도 반올림, 문서 예제 4건이 맞는다. |
| 텍스트 | `JIS` | `functions_text_bytes.rs`, `byte_width.rs` | 클린룸(`HALF_KANA_TO_FULL` 정적 LUT, `PD-413`) | 1줄(이름 하나를 더함) | 문서가 `DBCS`와 같은 설명을 쓰므로 같은 변환이다. |
| 텍스트 | `PHONETIC` | `functions_text_locale.rs`, `xlsx_phonetic.rs` | 클린룸(`ECMA-376` `<rPh>`·`<phoneticPr>`, `PD-319`) | 약 770 | XLSX `<rPh>`·`<phoneticPr>` 후리가나를 `SharedStrings`·`inlineStr`에서 UTF-16 경계 검증과 가나 종류 변환(`FullwidthKatakana`·`HalfwidthKatakana`·`Hiragana`·`NoConversion`)으로 읽어 보관·저장 왕복하며 `PHONETIC`은 첫 셀의 후리가나를 돌려준다(없으면 셀 글자). |
| 조회·참조 | `GROUPBY`, `PIVOTBY` | `functions_groupby.rs`, `groupby_axis.rs`, `groupby_funcs.rs`, `array_eval.rs`, `functions_array_shape.rs` | 클린룸(참조 B는 이름만 있음) | 약 1,412 | 문서의 8·11개 인수, `HSTACK`/`VSTACK` 다중 집계 함수 벡터(최대 64개·사용자 제목 쌍), 이타 축약 람다(`Closure.name`, 정의된 이름·`LET` 우선), 함수별 `wants_total`, 한쪽 축 생략(`PIVOTBY`) 및 양쪽 생략 `#VALUE!` 거부, `[MS-XLSX]` `_xleta.` 왕복. 합계·소계 글과 머리글 이름은 우리 선택. 훑는 양 800만, 칸 수는 배열 예산. |
| 조회·참조 | `GETPIVOTDATA` | `functions_pivot_data.rs` | 클린룸 | 257 | 피벗 정의를 `set_pivot_tables`로 등록해야 한다(앱은 평가 요청과 세션의 `pivots`로 등록, PD-292). 원본 행을 한 번 읽어 피벗 엔진 규칙으로 계산한다. |
| 웹 | `FILTERXML` | `functions_filterxml.rs`, `functions_filterxml_core.rs`, `xpath_arena.rs`, `xpath_ast.rs` | 클린룸(W3C XPath 1.0 + XML 트리 파서 크레이트) | 약 2,500 | `XmlSanitizer`로 DTD·ENTITY를 막은 뒤 XML 깊이(128)·노드(16,384)·XPath 크기(4 KiB/64단계/깊이 32/256노드)·실행 연산(200,000 op) 상한 안에서 12개 축과 핵심 함수 27종을 평가하고 세로 동적 배열이나 단일 스칼라로 돌려준다(PD-320). |
| 웹·조회·정보 | `WEBSERVICE`, `RTD`, `IMAGE`, `CALL`, `REGISTER.ID`, `STOCKHISTORY` | `functions_unavailable.rs` | 클린룸 | 약 50 | 이름만 알고 문서의 오류 값(`#VALUE!`, `#N/A`, `#BLOCKED!`, `#BLOCKED!`, `#BLOCKED!`, `#CONNECT!`)을 돌려준다(PD-271, PD-318). 없는 쪽으로 센다. |

### `FORECAST.ETS` 계열 4개 (PD-273 · PD-407)

참조 A의 `statistical/forecast.rs`는 네 함수를 `#N/IMPL!`를 돌려주는 빈 함수로 두었고 참조 B의 `forecast-ets*`도 빈 클래스다(앞의 비교표가 참조 A에 O를 준 것은 이름이 있다는 뜻이다). 공개 명세와 통계 교과서·논문만으로 작성한 클린룸 상태 공간 지수 평활(`functions_forecast_ets_cr.rs`, `functions_forecast_ets_opt.rs`, `functions_forecast_ets_args.rs`, 명세 `docs/forecast-ets-cleanroom.md`)을 쓰며, 상자 제약 Nelder-Mead 심플렉스 탐색(Lagarias·Reeds·Wright·Wright 1998)과 기수-2 FFT(Cooley·Tukey 1965)도 `PD-407`에서 전면 클린룸으로 교체했다.

| 인수·오류 | 이 엔진(함수 문서·클린룸) |
|---|---|
| 대상 날짜가 시계열 끝보다 앞 | `#NUM!` |
| 대상 날짜가 시계열 끝 | `FORECAST.ETS`는 끝 값, `.CONFINT`는 `#NUM!` |
| 일정한 간격이 없는 시계열 | `#NUM!`(달·분기·연 단위 날짜 일련번호는 달 번호로 정규화) |
| 값과 시계열 크기가 다름 | `#N/A` |
| 시즌 길이 | 0~8,760의 정수, 아니면 `#NUM!`(`SEASONALITY` 탐지 없음은 `0`) |
| 시즌 길이가 시계열의 절반 초과 | `#NUM!` |
| `aggregation` | 생략·0·1(평균)~7, 아니면 `#NUM!` |
| `data_completion` | 0, 1, 아니면 `#NUM!`(누락 30% 초과는 `#NUM!`) |
| `confidence_level` | 0 초과 1 미만, 아니면 `#NUM!` |
| `statistic_type` | 1~8, 아니면 `#NUM!`(베타·감마는 상태 공간 값, SMAPE는 비율) |
| 값·시계열의 글·빈 칸·논리값 | `#VALUE!`, 오류 값은 그 오류 |

신뢰구간은 비계절·계절 모두 상태 공간 닫힌 식 분산으로 계산해 재계산마다 같은 값을 돌려준다. 계절 주기 탐지는 Wiener-Khinchin 기수-2 FFT로 `O(N log N)`에 수행하며 시계열 길이 32,768, 예측 거리 `10^9` 걸음, 평가 단계(`MAX_EVAL_STEPS`와 마감), 배열 예산을 넘으면 Fail-Closed로 거부한다. 기준 앱의 비공개 평활 계수 선택 목적함수와의 미세 차이는 `docs/forecast-ets-cleanroom.md` 9장에 기록했다.

### 문서의 오류 값을 확인한 함수

- `WEBSERVICE`: 자료를 돌려줄 수 없으면 `#VALUE!`. 이름을 알고 이 값을 돌려준다.
- `FILTERXML`: 클린룸 XPath 1.0 평가기를 연결했고(PD-320) 유효하지 않은 XML·XPath·상한 초과·결과 없음이면 `#VALUE!`를 돌려준다.
- `RTD`: 실시간 서버가 없으면 `#N/A`. 이름을 알고 이 값을 돌려준다.
- 큐브 7개: 연결 이름이 통합 문서에 저장된 연결이 아니면 `#NAME?`이 문서의 값이라 지금 동작이 맞다.
- `IMAGE`·`CALL`·`REGISTER.ID`: 보안 설정·XLM 매크로 차단으로 `#BLOCKED!`를 돌려준다(PD-318).
- `STOCKHISTORY`: 온라인 시세 연결 없이 `#CONNECT!`를 돌려준다(PD-318). `WEBSERVICE`·`RTD`와 함께 인자 오류(`#REF!` 등)를 먼저 전파하고 필수 인자 수가 맞지 않으면 `#VALUE!`를 낸다.

## 정확도 수정 30건

기준은 함수 문서의 예제와 규칙이다. 참조 A나 B가 문서와 다르면 문서를 따랐고 그 경우는 "참조와 다름"으로 적었다.

| 번호 | 함수 | 바꾼 것 | 근거 |
|---|---|---|---|
| 1 | `ADDRESS` | 상대 R1C1은 행·열 번호를 대괄호에 그대로 쓴다(`ADDRESS(2,3,2,FALSE)` = `R2C[3]`). 전에는 수식 칸에서 센 차이를 썼다. | 문서 예제. 참조 A·B와 다름 |
| 2 | `TYPE` | 배열(범위, 배열 상수, 배열을 돌려주는 함수)은 64. | 문서 규칙 |
| 3 | `VLOOKUP` | 열 번호 1 미만은 `#VALUE!`(전에는 `#REF!`). | 문서 규칙 |
| 4 | `HLOOKUP` | 행 번호 1 미만은 `#VALUE!`. | 문서 규칙 |
| 5 | `INDEX` | 행이나 열 번호 0 또는 생략은 그 열·행·전체를 참조로 돌려준다(`SUM(INDEX(A1:B2,0,2))`가 2열 합계). 전에는 첫 칸만 읽었다. | 문서 규칙 |
| 6 | `INDEX` | 2차원 범위에 번호 하나면 그 행 전체. | 문서 규칙 |
| 7 | `INDEX` | 배열 상수와 배열 결과에도 5, 6번을 적용한다. | 문서 규칙 |
| 8 | `INDEX` | 음수 번호는 `#VALUE!`. | 문서 규칙 |
| 9 | `INDEX` | 4번째 인수 `area_num`을 받는다(1 초과 `#REF!`, 1 미만 `#VALUE!`). | 문서 규칙 |
| 10 | `LOOKUP` | 결과 벡터가 찾는 벡터와 방향이 달라도 위치로 읽는다. 길이가 다르면 전과 같이 `#REF!`. | 참조 A와 같음 |
| 11 | `CHOOSE` | 고른 인수가 참조면 참조로 돌려준다(`SUM(CHOOSE(2,A1:A2,A1:A3))`). | 문서 규칙 |
| 12 | `INDIRECT` | 두 번째 인수 FALSE일 때 R1C1 글을 읽는다(절대·상대·범위). | 문서 규칙 |
| 13 | `WEEKDAY` | 반환 형식 11~17. | 문서 규칙 |
| 14 | `NETWORKDAYS`, `NETWORKDAYS.INTL`, `WORKDAY`, `WORKDAY.INTL` | 휴일 목록에 날짜가 아닌 글이 있으면 `#VALUE!`(전에는 무시). | 문서 규칙 |
| 15 | `NETWORKDAYS.INTL`, `WORKDAY.INTL` | 0과 1이 아닌 길이의 주말 문자열(`"111110"`)은 `#VALUE!`. | 문서 규칙 |
| 16 | `NETWORKDAYS.INTL`, `WORKDAY.INTL` | 빈 칸을 가리킨 주말 인수는 0으로 읽어 `#NUM!`. | 참조 A와 같음 |
| 17 | `ACCRINTM` | `par` 생략 가능(1000). 전에는 `#VALUE!`. | 문서 규칙 |
| 18 | `ACCRINTM` | 발행일이 결제일 이상이면 `#NUM!`(전에는 0). | 문서 규칙. 참조 B와 다름 |
| 19 | `BASE` | 음수는 0으로 잘리는 값(-0.5)도 `#NUM!`. | 문서 규칙 |
| 20 | `DECIMAL` | 256자 이상은 `#VALUE!`. | 문서 규칙 |
| 21 | `DECIMAL` | 빈 글은 0. | 참조 A와 같음 |
| 22 | `CHAR` | 255 초과는 `#VALUE!`(`UNICHAR`은 유니코드 전체). | 문서 규칙 |
| 23 | `CHAR` | 128~159는 Windows-1252 글자(128은 `€`). | 문서 규칙 |
| 24 | `CODE` | 위의 역변환(`CODE("€")` = 128). | 문서 규칙 |
| 25 | `IFERROR`, `IFNA` | 값 배열이 대체 배열보다 작으면 모자란 자리는 `#N/A`로 보고 대체 값을 쓴다. | 참조 A와 같음 |
| 26 | `ISREF` | 배열을 돌려주는 함수(`FILTER` 등)는 참조가 아니다. | 참조 A와 같음 |
| 27 | 텍스트 18개 | 배열 인수를 원소별로 계산: `UNICHAR`, `UNICODE`, `CLEAN`, `ENCODEURL`, `NUMBERVALUE`, `DOLLAR`, `FIXED`, `TEXTBEFORE`, `TEXTAFTER`, `LENB`·`LEFTB`·`RIGHTB`·`MIDB`·`FINDB`·`SEARCHB`·`REPLACEB`, `ASC`, `DBCS`. | 동적 배열 규칙 |
| 28 | 날짜 9개 | `WEEKDAY`, `WEEKNUM`, `ISOWEEKNUM`, `DATEVALUE`, `TIMEVALUE`, `EOMONTH`, `DAYS360`, `DATEDIF`, `YEARFRAC`. | 동적 배열 규칙 |
| 29 | 공학·통계 35개 | 비트 5개, 진법 변환 12개, `DELTA`, `GESTEP`, `ERF` 계열 4개, `PHI`, `GAUSS`, `FISHER`, `FISHERINV`, 정규분포 8개. | 동적 배열 규칙 |
| 30 | 수학 25개 | `ACOSH`, `ASINH`, `ATANH`, `ACOT`, `ACOTH`, `COT`, `COTH`, `CSC`, `CSCH`, `SEC`, `SECH`, `COMBIN`, `COMBINA`, `FACTDOUBLE`, `SQRTPI`, `ROUNDBANK`, `CEILING.MATH` 계열 4개, `BASE`, `DECIMAL`, `ARABIC`, `ROMAN`. | 동적 배열 규칙 |

추가 수정: 배열 원소가 된 빈 칸이 `Expr::Text("")`로 바뀌어 `SUM(ABS(A1:A3))`가 `#VALUE!`이던 것을 빈 칸 식(`Expr::Blank`)으로 넘기고, 숫자 인수의 빈 칸을 0으로 읽는다(`ABS(Z99)` = 0, `NOT` 빈 칸 = TRUE, `ISBLANK(범위)`). PD-476에서는 `ACCRINT`(기준 1~3·결제일>첫 이자일·`calc_method=FALSE`·단기/장기 준이표 구간)·`ODDFPRICE` 계열(말일 앵커 장기 단수기간 역산) 일수 계산, 통계·집계 함수의 생략 위치 인수(`Expr::Missing` → 0) 대 빈 셀(`Expr::Blank` → 무시)·`COUNT` 직접 스칼라 강제 변환, 오류 검사·추적 화살표 UI의 `#BLOCKED!`·`#CONNECT!` 인식을 함께 정합시켰다.

27~30은 배열 인수가 들어갈 때만 새 길을 탄다. 한 칸 인수의 수식은 전과 같은 길이라 재계산 속도는 변하지 않는다.

## 클린룸 표준 적합성 시험 체계 (PD-413)

기존 외부 수식 엔진·포맷 이식 시험 모음과 영문 서식 픽스처를 모두 삭제하고 `OASIS OpenFormula 1.3`, `ECMA-376 Part 1 (§18.2–§18.17, §18.8.31)`, `NIST DLMF Chapter 10`, Householder QR / Doolittle LU 항등식, `EC Council Regulation 2866/98`, 태국 왕립학회 숫자 표기 규범에 기반한 클린룸 시험 체계(`sheet_openformula_conformance/`, `sheet_openformula_limits.rs`, `sheet_openformula_bench.rs`, `numfmt_vectors.rs`, `sheet_dynamic_*.rs`, `sheet_text_locale_functions.rs`)로 전면 교체했다.

- **핵심 적합성·한도·벤치마크(`crates/easyoffice-sheet/tests/sheet_openformula_conformance/`, `sheet_openformula_limits.rs`, `sheet_openformula_bench.rs`)**: 동적 배열·람다·집계(`SUBTOTAL`/`AGGREGATE`), 유가증권·채권·현금흐름(`PRICE`/`YIELD`/`MDURATION`/단수기간 왕복), 날짜·근무일(`1900` 윤년 경계·`ISOWEEKNUM`·주말 비트마스크), 공학·특수함수(`BESSEL*` Wronskian 항등식·`CONVERT` SI 접두어 및 정밀 상수·복소 쌍곡/역삼각 점근식), 논리·조회(`SHEET`/`SHEETS`/`CELL`/`INFO`/`LOOKUP`), 행렬·수학(`MDETERM`/`MINVERSE`/`MMULT` LU 항등식·은행원 반올림), 통계·분포·검정(`DB`·분산·고기준값 상쇄 내성·연속/이산 역분포 왕복·가설 검정), 텍스트·정규식·태국어·유로 삼각환산과 Fail-Closed 예산 상한(`MAX_BESSEL_ORDER`, `MAX_COUPON_STEPS`, `MAX_VDB_PERIODS`, `MAX_MATRIX_CELLS`, `MAX_INVERT_DIM`, `MAX_MMULT_OPS`, `MAX_SPLIT_WORK`, `REGEX_NEST_LIMIT`)을 직접 검증한다.
- **동적 배열·로캘·서식 클린룸 시험(`sheet_dynamic_*.rs`, `sheet_text_locale_functions.rs`, `numfmt_vectors.rs`)**: `ISOMITTED`, `LAMBDA`, `LET`, `RANDARRAY`, `SEQUENCE`, `SORT`/`FILTER`/`UNIQUE`, `TAKE`/`DROP`, `TOCOL`/`TOROW`, 1,000개 무작위 시트 고정점·순서 무관성 성질 시험, `BAHTTEXT`/`EUROCONVERT`, `ECMA-376 §18.8.31` 서식 구문·연분수·조건부 구역 시험을 클린룸 입력으로 다시 작성했으며 `function_coverage_tests::test_f12_canonical_coverage_completeness`가 전 지원 함수 100% 호출 피복을 확인한다.
- **반올림 15자리 유효숫자 정밀도(`functions_math.rs`, `sig_digits.rs`)**: `ROUND`·`ROUNDUP`·`ROUNDDOWN`·`TRUNC`·`FLOOR`·`CEILING`·`MROUND`는 스택 버퍼 15자리 유효숫자 포맷·정규화(`to_excel_precision`, `round_to_digits`, `math_mround`)를 통해 `ROUNDBANK`/`CEILING.MATH`/`FLOOR.MATH`와 함께 표준 반올림 결과를 일관되게 유지한다.
- **구현 규약 분리**: `PD-026`·`PD-335`에 따라 순환 참조는 `#NUM!` 대신 별도 순환 플래그로 보고하고, `M/D/Y`·`D/M/Y` 모호 날짜 글은 한국어 로캘(`ko-KR`) 기준으로 `#VALUE!`를 반환하며, `SEQUENCE`·`RANDARRAY`의 시트 경계 초과 및 미닫힌 괄호는 표준 오류(`#SPILL!`, `#VALUE!`)로 Fail-Closed 거부한다.

## 전체 비교표

"우리"는 이 브랜치 기준이다. O는 있음, -는 없음이다. 참조 열의 O는 이름이 있다는 뜻이고 몸체가 없는 이름도 센다(`FORECAST.ETS` 계열, 참조 B의 `GROUPBY`·`GETPIVOTDATA`·`IMAGE`). `FORECAST.ETS` 계열의 우리 O는 클린룸 구현이다(PD-273).

| 함수 | 우리 | 참조 A | 참조 B | 참조 C | 범주 |
|---|:-:|:-:|:-:|:-:|---|
| `AVEDEV` | O | O | O | O | 통계 |
| `AVERAGE` | O | O | O | O | 통계 |
| `AVERAGEA` | O | O | O | O | 통계 |
| `AVERAGEIF` | O | O | O | O | 통계 |
| `AVERAGEIFS` | O | O | O | O | 통계 |
| `BETA.DIST` | O | O | O | O | 통계 |
| `BETA.INV` | O | O | O | O | 통계 |
| `BINOM.DIST` | O | O | O | O | 통계 |
| `BINOM.DIST.RANGE` | O | O | O | O | 통계 |
| `BINOM.INV` | O | O | O | O | 통계 |
| `CHISQ.DIST` | O | O | O | O | 통계 |
| `CHISQ.DIST.RT` | O | O | O | O | 통계 |
| `CHISQ.INV` | O | O | O | O | 통계 |
| `CHISQ.INV.RT` | O | O | O | O | 통계 |
| `CHISQ.TEST` | O | O | O | O | 통계 |
| `CONFIDENCE.NORM` | O | O | O | O | 통계 |
| `CONFIDENCE.T` | O | O | O | O | 통계 |
| `CORREL` | O | O | O | O | 통계 |
| `COUNT` | O | O | O | O | 통계 |
| `COUNTA` | O | O | O | O | 통계 |
| `COUNTBLANK` | O | O | O | O | 통계 |
| `COUNTIF` | O | O | O | O | 통계 |
| `COUNTIFS` | O | O | O | O | 통계 |
| `COVARIANCE.P` | O | O | O | O | 통계 |
| `COVARIANCE.S` | O | O | O | O | 통계 |
| `DEVSQ` | O | O | O | O | 통계 |
| `EXPON.DIST` | O | O | O | O | 통계 |
| `F.DIST` | O | O | O | O | 통계 |
| `F.DIST.RT` | O | O | O | O | 통계 |
| `F.INV` | O | O | O | O | 통계 |
| `F.INV.RT` | O | O | O | O | 통계 |
| `F.TEST` | O | O | O | O | 통계 |
| `FISHER` | O | O | O | O | 통계 |
| `FISHERINV` | O | O | O | O | 통계 |
| `FORECAST` | O | O | O | O | 통계 |
| `FORECAST.ETS` | O | O | - | - | 통계 |
| `FORECAST.ETS.CONFINT` | O | O | - | - | 통계 |
| `FORECAST.ETS.SEASONALITY` | O | O | - | - | 통계 |
| `FORECAST.ETS.STAT` | O | O | - | - | 통계 |
| `FORECAST.LINEAR` | O | O | O | - | 통계 |
| `FREQUENCY` | O | O | O | O | 통계 |
| `GAMMA` | O | O | O | O | 통계 |
| `GAMMA.DIST` | O | O | O | O | 통계 |
| `GAMMA.INV` | O | O | O | O | 통계 |
| `GAMMALN` | O | O | O | O | 통계 |
| `GAMMALN.PRECISE` | O | O | O | O | 통계 |
| `GAUSS` | O | O | O | O | 통계 |
| `GEOMEAN` | O | O | O | O | 통계 |
| `GROWTH` | O | O | O | O | 통계 |
| `HARMEAN` | O | O | O | O | 통계 |
| `HYPGEOM.DIST` | O | O | O | O | 통계 |
| `INTERCEPT` | O | O | O | O | 통계 |
| `KURT` | O | O | O | O | 통계 |
| `LARGE` | O | O | O | O | 통계 |
| `LINEST` | O | O | O | O | 통계 |
| `LOGEST` | O | O | O | O | 통계 |
| `LOGNORM.DIST` | O | O | O | O | 통계 |
| `LOGNORM.INV` | O | O | O | O | 통계 |
| `MAX` | O | O | O | O | 통계 |
| `MAXA` | O | O | O | O | 통계 |
| `MAXIFS` | O | O | O | O | 통계 |
| `MEDIAN` | O | O | O | O | 통계 |
| `MIN` | O | O | O | O | 통계 |
| `MINA` | O | O | O | O | 통계 |
| `MINIFS` | O | O | O | O | 통계 |
| `MODE.MULT` | O | O | O | O | 통계 |
| `MODE.SNGL` | O | O | O | O | 통계 |
| `NEGBINOM.DIST` | O | O | O | O | 통계 |
| `NORM.DIST` | O | O | O | O | 통계 |
| `NORM.S.DIST` | O | O | O | O | 통계 |
| `NORM.S.INV` | O | O | O | O | 통계 |
| `NORMINV` | O | O | O | O | 통계 |
| `PEARSON` | O | O | O | O | 통계 |
| `PERCENTILE.EXC` | O | O | O | O | 통계 |
| `PERCENTILE.INC` | O | O | O | O | 통계 |
| `PERCENTRANK.EXC` | O | O | O | O | 통계 |
| `PERCENTRANK.INC` | O | O | O | O | 통계 |
| `PERMUT` | O | O | O | O | 통계 |
| `PERMUTATIONA` | O | O | O | O | 통계 |
| `PHI` | O | O | O | O | 통계 |
| `POISSON.DIST` | O | O | O | O | 통계 |
| `PROB` | O | O | O | O | 통계 |
| `QUARTILE.EXC` | O | O | O | O | 통계 |
| `QUARTILE.INC` | O | O | O | O | 통계 |
| `RANK.AVG` | O | O | O | O | 통계 |
| `RANK.EQ` | O | O | O | O | 통계 |
| `RSQ` | O | O | O | O | 통계 |
| `SKEW` | O | O | O | O | 통계 |
| `SKEW.P` | O | O | O | O | 통계 |
| `SLOPE` | O | O | O | O | 통계 |
| `SMALL` | O | O | O | O | 통계 |
| `STANDARDIZE` | O | O | O | O | 통계 |
| `STDEV.P` | O | O | O | O | 통계 |
| `STDEV.S` | O | O | O | O | 통계 |
| `STDEVA` | O | O | O | O | 통계 |
| `STDEVPA` | O | O | O | O | 통계 |
| `STEYX` | O | O | O | O | 통계 |
| `T.DIST` | O | O | O | O | 통계 |
| `T.DIST.2T` | O | O | O | - | 통계 |
| `T.DIST.RT` | O | O | O | O | 통계 |
| `T.INV` | O | O | O | O | 통계 |
| `T.INV.2T` | O | O | O | - | 통계 |
| `T.TEST` | O | O | O | O | 통계 |
| `TREND` | O | O | O | O | 통계 |
| `TRIMMEAN` | O | O | O | O | 통계 |
| `VAR.P` | O | O | O | O | 통계 |
| `VAR.S` | O | O | O | O | 통계 |
| `VARA` | O | O | O | O | 통계 |
| `VARPA` | O | O | O | O | 통계 |
| `WEIBULL.DIST` | O | O | O | O | 통계 |
| `Z.TEST` | O | O | O | O | 통계 |
| `ABS` | O | O | O | O | 수학·삼각 |
| `ACOS` | O | O | O | O | 수학·삼각 |
| `ACOSH` | O | O | O | O | 수학·삼각 |
| `ACOT` | O | O | O | O | 수학·삼각 |
| `ACOTH` | O | O | O | O | 수학·삼각 |
| `AGGREGATE` | O | - | O | O | 수학·삼각 |
| `ARABIC` | O | O | O | O | 수학·삼각 |
| `ASIN` | O | O | O | O | 수학·삼각 |
| `ASINH` | O | O | O | O | 수학·삼각 |
| `ATAN` | O | O | O | O | 수학·삼각 |
| `ATAN2` | O | O | O | O | 수학·삼각 |
| `ATANH` | O | O | O | O | 수학·삼각 |
| `BASE` | O | O | O | O | 수학·삼각 |
| `CEILING.MATH` | O | O | O | O | 수학·삼각 |
| `CEILING.PRECISE` | O | O | O | O | 수학·삼각 |
| `COMBIN` | O | O | O | O | 수학·삼각 |
| `COMBINA` | O | O | O | O | 수학·삼각 |
| `COS` | O | O | O | O | 수학·삼각 |
| `COSH` | O | O | O | O | 수학·삼각 |
| `COT` | O | O | O | O | 수학·삼각 |
| `COTH` | O | O | O | O | 수학·삼각 |
| `CSC` | O | O | O | O | 수학·삼각 |
| `CSCH` | O | O | O | O | 수학·삼각 |
| `DECIMAL` | O | O | O | O | 수학·삼각 |
| `DEGREES` | O | O | O | O | 수학·삼각 |
| `EVEN` | O | O | O | O | 수학·삼각 |
| `EXP` | O | O | O | O | 수학·삼각 |
| `FACT` | O | O | O | O | 수학·삼각 |
| `FACTDOUBLE` | O | O | O | O | 수학·삼각 |
| `FLOOR.MATH` | O | O | O | O | 수학·삼각 |
| `FLOOR.PRECISE` | O | O | O | O | 수학·삼각 |
| `GCD` | O | O | O | O | 수학·삼각 |
| `INT` | O | O | O | O | 수학·삼각 |
| `ISO.CEILING` | O | O | O | - | 수학·삼각 |
| `LCM` | O | O | O | O | 수학·삼각 |
| `LN` | O | O | O | O | 수학·삼각 |
| `LOG` | O | O | O | O | 수학·삼각 |
| `LOG10` | O | O | O | O | 수학·삼각 |
| `MDETERM` | O | O | O | - | 수학·삼각 |
| `MINVERSE` | O | O | O | - | 수학·삼각 |
| `MMULT` | O | O | O | O | 수학·삼각 |
| `MOD` | O | O | O | O | 수학·삼각 |
| `MROUND` | O | O | O | O | 수학·삼각 |
| `MULTINOMIAL` | O | O | O | O | 수학·삼각 |
| `MUNIT` | O | O | O | O | 수학·삼각 |
| `ODD` | O | O | O | O | 수학·삼각 |
| `PERCENTOF` | O | O | O | - | 수학·삼각 |
| `PI` | O | O | O | O | 수학·삼각 |
| `POWER` | O | O | O | O | 수학·삼각 |
| `PRODUCT` | O | O | O | O | 수학·삼각 |
| `QUOTIENT` | O | O | O | O | 수학·삼각 |
| `RADIANS` | O | O | O | O | 수학·삼각 |
| `RAND` | O | O | O | O | 수학·삼각 |
| `RANDARRAY` | O | O | O | - | 수학·삼각 |
| `RANDBETWEEN` | O | O | O | O | 수학·삼각 |
| `ROMAN` | O | O | O | O | 수학·삼각 |
| `ROUND` | O | O | O | O | 수학·삼각 |
| `ROUNDDOWN` | O | O | O | O | 수학·삼각 |
| `ROUNDUP` | O | O | O | O | 수학·삼각 |
| `SEC` | O | O | O | O | 수학·삼각 |
| `SECH` | O | O | O | O | 수학·삼각 |
| `SEQUENCE` | O | O | O | - | 수학·삼각 |
| `SERIESSUM` | O | O | O | O | 수학·삼각 |
| `SIGN` | O | O | O | O | 수학·삼각 |
| `SIN` | O | O | O | O | 수학·삼각 |
| `SINH` | O | O | O | O | 수학·삼각 |
| `SQRT` | O | O | O | O | 수학·삼각 |
| `SQRTPI` | O | O | O | O | 수학·삼각 |
| `SUBTOTAL` | O | O | O | O | 수학·삼각 |
| `SUM` | O | O | O | O | 수학·삼각 |
| `SUMIF` | O | O | O | O | 수학·삼각 |
| `SUMIFS` | O | O | O | O | 수학·삼각 |
| `SUMPRODUCT` | O | O | O | O | 수학·삼각 |
| `SUMSQ` | O | O | O | O | 수학·삼각 |
| `SUMX2MY2` | O | O | O | O | 수학·삼각 |
| `SUMX2PY2` | O | O | O | O | 수학·삼각 |
| `SUMXMY2` | O | O | O | O | 수학·삼각 |
| `TAN` | O | O | O | O | 수학·삼각 |
| `TANH` | O | O | O | O | 수학·삼각 |
| `TRUNC` | O | O | O | O | 수학·삼각 |
| `ACCRINT` | O | O | O | O | 재무 |
| `ACCRINTM` | O | O | O | - | 재무 |
| `AMORDEGRC` | O | O | O | - | 재무 |
| `AMORLINC` | O | O | O | - | 재무 |
| `COUPDAYBS` | O | O | O | - | 재무 |
| `COUPDAYS` | O | O | O | O | 재무 |
| `COUPDAYSNC` | O | O | O | - | 재무 |
| `COUPNCD` | O | O | O | - | 재무 |
| `COUPNUM` | O | O | O | - | 재무 |
| `COUPPCD` | O | O | O | - | 재무 |
| `CUMIPMT` | O | O | O | O | 재무 |
| `CUMPRINC` | O | O | O | O | 재무 |
| `DB` | O | O | O | O | 재무 |
| `DDB` | O | O | O | O | 재무 |
| `DISC` | O | O | O | O | 재무 |
| `DOLLARDE` | O | O | O | O | 재무 |
| `DOLLARFR` | O | O | O | O | 재무 |
| `DURATION` | O | O | O | - | 재무 |
| `EFFECT` | O | O | O | O | 재무 |
| `FV` | O | O | O | O | 재무 |
| `FVSCHEDULE` | O | O | O | O | 재무 |
| `INTRATE` | O | O | O | - | 재무 |
| `IPMT` | O | O | O | O | 재무 |
| `IRR` | O | O | O | O | 재무 |
| `ISPMT` | O | O | O | O | 재무 |
| `MDURATION` | O | O | O | - | 재무 |
| `MIRR` | O | O | O | O | 재무 |
| `NOMINAL` | O | O | O | O | 재무 |
| `NPER` | O | O | O | O | 재무 |
| `NPV` | O | O | O | O | 재무 |
| `ODDFPRICE` | O | O | O | - | 재무 |
| `ODDFYIELD` | O | O | O | - | 재무 |
| `ODDLPRICE` | O | O | O | - | 재무 |
| `ODDLYIELD` | O | O | O | - | 재무 |
| `PDURATION` | O | O | O | O | 재무 |
| `PMT` | O | O | O | O | 재무 |
| `PPMT` | O | O | O | O | 재무 |
| `PRICE` | O | O | O | - | 재무 |
| `PRICEDISC` | O | O | O | O | 재무 |
| `PRICEMAT` | O | O | O | - | 재무 |
| `PV` | O | O | O | O | 재무 |
| `RATE` | O | O | O | O | 재무 |
| `RECEIVED` | O | O | O | - | 재무 |
| `RRI` | O | O | O | O | 재무 |
| `SLN` | O | O | O | O | 재무 |
| `SYD` | O | O | O | O | 재무 |
| `TBILLEQ` | O | O | O | O | 재무 |
| `TBILLPRICE` | O | O | O | O | 재무 |
| `TBILLYIELD` | O | O | O | O | 재무 |
| `VDB` | O | O | O | - | 재무 |
| `XIRR` | O | O | O | O | 재무 |
| `XNPV` | O | O | O | O | 재무 |
| `YIELD` | O | O | O | - | 재무 |
| `YIELDDISC` | O | O | O | - | 재무 |
| `YIELDMAT` | O | O | O | - | 재무 |
| `BESSELI` | O | O | O | O | 공학 |
| `BESSELJ` | O | O | O | O | 공학 |
| `BESSELK` | O | O | O | O | 공학 |
| `BESSELY` | O | O | O | O | 공학 |
| `BIN2DEC` | O | O | O | O | 공학 |
| `BIN2HEX` | O | O | O | O | 공학 |
| `BIN2OCT` | O | O | O | O | 공학 |
| `BITAND` | O | O | O | O | 공학 |
| `BITLSHIFT` | O | O | O | O | 공학 |
| `BITOR` | O | O | O | O | 공학 |
| `BITRSHIFT` | O | O | O | O | 공학 |
| `BITXOR` | O | O | O | O | 공학 |
| `COMPLEX` | O | O | O | O | 공학 |
| `CONVERT` | O | O | O | O | 공학 |
| `DEC2BIN` | O | O | O | O | 공학 |
| `DEC2HEX` | O | O | O | O | 공학 |
| `DEC2OCT` | O | O | O | O | 공학 |
| `DELTA` | O | O | O | O | 공학 |
| `ERF` | O | O | O | O | 공학 |
| `ERF.PRECISE` | O | O | O | - | 공학 |
| `ERFC` | O | O | O | O | 공학 |
| `ERFC.PRECISE` | O | O | O | - | 공학 |
| `GESTEP` | O | O | O | O | 공학 |
| `HEX2BIN` | O | O | O | O | 공학 |
| `HEX2DEC` | O | O | O | O | 공학 |
| `HEX2OCT` | O | O | O | O | 공학 |
| `IMABS` | O | O | O | O | 공학 |
| `IMAGINARY` | O | O | O | O | 공학 |
| `IMARGUMENT` | O | O | O | O | 공학 |
| `IMCONJUGATE` | O | O | O | O | 공학 |
| `IMCOS` | O | O | O | O | 공학 |
| `IMCOSH` | O | O | O | O | 공학 |
| `IMCOT` | O | O | O | O | 공학 |
| `IMCSC` | O | O | O | O | 공학 |
| `IMCSCH` | O | O | O | O | 공학 |
| `IMDIV` | O | O | O | O | 공학 |
| `IMEXP` | O | O | O | O | 공학 |
| `IMLN` | O | O | O | O | 공학 |
| `IMLOG10` | O | O | O | O | 공학 |
| `IMLOG2` | O | O | O | O | 공학 |
| `IMPOWER` | O | O | O | O | 공학 |
| `IMPRODUCT` | O | O | O | O | 공학 |
| `IMREAL` | O | O | O | O | 공학 |
| `IMSEC` | O | O | O | O | 공학 |
| `IMSECH` | O | O | O | O | 공학 |
| `IMSIN` | O | O | O | O | 공학 |
| `IMSINH` | O | O | O | O | 공학 |
| `IMSQRT` | O | O | O | O | 공학 |
| `IMSUB` | O | O | O | O | 공학 |
| `IMSUM` | O | O | O | O | 공학 |
| `IMTAN` | O | O | O | O | 공학 |
| `OCT2BIN` | O | O | O | O | 공학 |
| `OCT2DEC` | O | O | O | O | 공학 |
| `OCT2HEX` | O | O | O | O | 공학 |
| `ARRAYTOTEXT` | O | O | O | - | 텍스트 |
| `ASC` | O | O | O | - | 텍스트 |
| `BAHTTEXT` | O | - | O | - | 텍스트 |
| `CHAR` | O | O | O | O | 텍스트 |
| `CLEAN` | O | O | O | O | 텍스트 |
| `CODE` | O | O | O | O | 텍스트 |
| `CONCAT` | O | O | O | O | 텍스트 |
| `CONCATENATE` | O | O | O | O | 텍스트 |
| `DBCS` | O | - | O | - | 텍스트 |
| `DETECTLANGUAGE` | - | - | - | - | 텍스트 |
| `DOLLAR` | O | O | O | O | 텍스트 |
| `EXACT` | O | O | O | O | 텍스트 |
| `FIND` | O | O | O | O | 텍스트 |
| `FINDB` | O | O | O | - | 텍스트 |
| `FIXED` | O | O | O | O | 텍스트 |
| `JIS` | O | - | - | - | 텍스트 |
| `LEFT` | O | O | O | O | 텍스트 |
| `LEFTB` | O | O | O | - | 텍스트 |
| `LEN` | O | O | O | O | 텍스트 |
| `LENB` | O | O | O | - | 텍스트 |
| `LOWER` | O | O | O | O | 텍스트 |
| `MID` | O | O | O | O | 텍스트 |
| `MIDB` | O | O | O | - | 텍스트 |
| `NUMBERVALUE` | O | O | O | O | 텍스트 |
| `PHONETIC` | O | - | - | - | 텍스트 |
| `PROPER` | O | O | O | O | 텍스트 |
| `REGEXEXTRACT` | O | O | O | - | 텍스트 |
| `REGEXREPLACE` | O | O | O | - | 텍스트 |
| `REGEXTEST` | O | O | O | - | 텍스트 |
| `REPLACE` | O | O | O | O | 텍스트 |
| `REPLACEB` | O | O | O | - | 텍스트 |
| `REPT` | O | O | O | O | 텍스트 |
| `RIGHT` | O | O | O | O | 텍스트 |
| `RIGHTB` | O | O | O | - | 텍스트 |
| `SEARCH` | O | O | O | O | 텍스트 |
| `SEARCHB` | O | O | O | - | 텍스트 |
| `SUBSTITUTE` | O | O | O | O | 텍스트 |
| `T` | O | O | O | O | 텍스트 |
| `TEXT` | O | O | O | O | 텍스트 |
| `TEXTAFTER` | O | O | O | - | 텍스트 |
| `TEXTBEFORE` | O | O | O | - | 텍스트 |
| `TEXTJOIN` | O | O | O | O | 텍스트 |
| `TEXTSPLIT` | O | O | O | - | 텍스트 |
| `TRANSLATE` | - | - | - | - | 텍스트 |
| `TRIM` | O | O | O | O | 텍스트 |
| `UNICHAR` | O | O | O | O | 텍스트 |
| `UNICODE` | O | O | O | O | 텍스트 |
| `UPPER` | O | O | O | O | 텍스트 |
| `VALUE` | O | O | O | O | 텍스트 |
| `VALUETOTEXT` | O | O | O | - | 텍스트 |
| `BETADIST` | O | O | O | O | 호환성 |
| `BETAINV` | O | O | O | O | 호환성 |
| `BINOMDIST` | O | O | O | O | 호환성 |
| `CEILING` | O | O | O | O | 호환성 |
| `CHIDIST` | O | O | O | O | 호환성 |
| `CHIINV` | O | O | O | O | 호환성 |
| `CHITEST` | O | O | O | O | 호환성 |
| `CONFIDENCE` | O | O | O | - | 호환성 |
| `COVAR` | O | O | O | O | 호환성 |
| `CRITBINOM` | O | O | O | O | 호환성 |
| `EXPONDIST` | O | O | O | O | 호환성 |
| `FDIST` | O | O | O | O | 호환성 |
| `FINV` | O | O | O | O | 호환성 |
| `FLOOR` | O | O | O | O | 호환성 |
| `FTEST` | O | O | O | O | 호환성 |
| `GAMMADIST` | O | O | O | O | 호환성 |
| `GAMMAINV` | O | O | O | O | 호환성 |
| `HYPGEOMDIST` | O | O | O | O | 호환성 |
| `LOGINV` | O | O | O | O | 호환성 |
| `LOGNORMDIST` | O | O | O | O | 호환성 |
| `MODE` | O | O | O | - | 호환성 |
| `NEGBINOMDIST` | O | O | O | O | 호환성 |
| `NORM.INV` | O | O | O | O | 호환성 |
| `NORMDIST` | O | O | O | O | 호환성 |
| `NORMSDIST` | O | O | O | O | 호환성 |
| `NORMSINV` | O | O | O | O | 호환성 |
| `PERCENTILE` | O | O | O | - | 호환성 |
| `PERCENTRANK` | O | O | O | - | 호환성 |
| `POISSON` | O | O | O | - | 호환성 |
| `QUARTILE` | O | O | O | - | 호환성 |
| `RANK` | O | O | O | - | 호환성 |
| `STDEV` | O | O | O | - | 호환성 |
| `STDEVP` | O | O | O | O | 호환성 |
| `TDIST` | O | O | O | O | 호환성 |
| `TINV` | O | O | O | O | 호환성 |
| `TTEST` | O | O | O | O | 호환성 |
| `VAR` | O | O | O | - | 호환성 |
| `VARP` | O | O | O | O | 호환성 |
| `WEIBULL` | O | O | O | - | 호환성 |
| `ZTEST` | O | O | O | O | 호환성 |
| `ADDRESS` | O | O | O | - | 조회·참조 |
| `AREAS` | O | O | O | - | 조회·참조 |
| `CHOOSE` | O | O | O | O | 조회·참조 |
| `CHOOSECOLS` | O | O | O | O | 조회·참조 |
| `CHOOSEROWS` | O | O | O | O | 조회·참조 |
| `COLUMN` | O | O | O | O | 조회·참조 |
| `COLUMNS` | O | O | O | O | 조회·참조 |
| `DROP` | O | O | O | O | 조회·참조 |
| `EXPAND` | O | O | O | O | 조회·참조 |
| `FILTER` | O | O | O | - | 조회·참조 |
| `FORMULATEXT` | O | O | O | - | 조회·참조 |
| `GETPIVOTDATA` | O | - | O | - | 조회·참조 |
| `GROUPBY` | O | - | O | - | 조회·참조 |
| `HLOOKUP` | O | O | O | O | 조회·참조 |
| `HSTACK` | O | O | O | O | 조회·참조 |
| `HYPERLINK` | O | O | O | - | 조회·참조 |
| `IMAGE` | - | - | O | - | 조회·참조 |
| `INDEX` | O | O | O | O | 조회·참조 |
| `INDIRECT` | O | O | O | - | 조회·참조 |
| `LOOKUP` | O | O | O | O | 조회·참조 |
| `MATCH` | O | O | O | O | 조회·참조 |
| `OFFSET` | O | O | O | - | 조회·참조 |
| `PIVOTBY` | O | - | - | - | 조회·참조 |
| `ROW` | O | O | O | O | 조회·참조 |
| `ROWS` | O | O | O | O | 조회·참조 |
| `RTD` | - | - | - | - | 조회·참조 |
| `SORT` | O | O | O | O | 조회·참조 |
| `SORTBY` | O | O | O | - | 조회·참조 |
| `TAKE` | O | O | O | O | 조회·참조 |
| `TOCOL` | O | O | O | - | 조회·참조 |
| `TOROW` | O | O | O | - | 조회·참조 |
| `TRANSPOSE` | O | O | O | O | 조회·참조 |
| `TRIMRANGE` | O | O | - | - | 조회·참조 |
| `UNIQUE` | O | O | O | O | 조회·참조 |
| `VLOOKUP` | O | O | O | O | 조회·참조 |
| `VSTACK` | O | O | O | O | 조회·참조 |
| `WRAPCOLS` | O | O | O | - | 조회·참조 |
| `WRAPROWS` | O | O | O | - | 조회·참조 |
| `XLOOKUP` | O | O | O | - | 조회·참조 |
| `XMATCH` | O | O | O | - | 조회·참조 |
| `DATE` | O | O | O | O | 날짜·시간 |
| `DATEDIF` | O | O | O | O | 날짜·시간 |
| `DATEVALUE` | O | O | O | O | 날짜·시간 |
| `DAY` | O | O | O | O | 날짜·시간 |
| `DAYS` | O | O | O | O | 날짜·시간 |
| `DAYS360` | O | O | O | O | 날짜·시간 |
| `EDATE` | O | O | O | O | 날짜·시간 |
| `EOMONTH` | O | O | O | O | 날짜·시간 |
| `HOUR` | O | O | O | O | 날짜·시간 |
| `ISOWEEKNUM` | O | O | O | O | 날짜·시간 |
| `MINUTE` | O | O | O | O | 날짜·시간 |
| `MONTH` | O | O | O | O | 날짜·시간 |
| `NETWORKDAYS` | O | O | O | O | 날짜·시간 |
| `NETWORKDAYS.INTL` | O | O | O | O | 날짜·시간 |
| `NOW` | O | O | O | O | 날짜·시간 |
| `SECOND` | O | O | O | O | 날짜·시간 |
| `TIME` | O | O | O | O | 날짜·시간 |
| `TIMEVALUE` | O | O | O | O | 날짜·시간 |
| `TODAY` | O | O | O | O | 날짜·시간 |
| `WEEKDAY` | O | O | O | O | 날짜·시간 |
| `WEEKNUM` | O | O | O | O | 날짜·시간 |
| `WORKDAY` | O | O | O | O | 날짜·시간 |
| `WORKDAY.INTL` | O | O | O | O | 날짜·시간 |
| `YEAR` | O | O | O | O | 날짜·시간 |
| `YEARFRAC` | O | O | O | O | 날짜·시간 |
| `CELL` | O | O | O | O | 정보 |
| `ERROR.TYPE` | O | O | O | O | 정보 |
| `INFO` | O | O | O | - | 정보 |
| `ISBLANK` | O | O | O | O | 정보 |
| `ISERR` | O | O | O | O | 정보 |
| `ISERROR` | O | O | O | O | 정보 |
| `ISEVEN` | O | O | O | O | 정보 |
| `ISFORMULA` | O | O | O | - | 정보 |
| `ISLOGICAL` | O | O | O | O | 정보 |
| `ISNA` | O | O | O | O | 정보 |
| `ISNONTEXT` | O | O | O | O | 정보 |
| `ISNUMBER` | O | O | O | O | 정보 |
| `ISODD` | O | O | O | O | 정보 |
| `ISOMITTED` | O | O | - | - | 정보 |
| `ISREF` | O | O | O | - | 정보 |
| `ISTEXT` | O | O | O | O | 정보 |
| `N` | O | O | O | O | 정보 |
| `NA` | O | O | O | O | 정보 |
| `SHEET` | O | O | O | - | 정보 |
| `SHEETS` | O | O | O | - | 정보 |
| `STOCKHISTORY` | - | - | - | - | 정보 |
| `TYPE` | O | O | O | O | 정보 |
| `AND` | O | O | O | O | 논리 |
| `BYCOL` | O | O | O | - | 논리 |
| `BYROW` | O | O | O | - | 논리 |
| `FALSE` | O | O | O | O | 논리 |
| `IF` | O | O | O | O | 논리 |
| `IFERROR` | O | O | O | O | 논리 |
| `IFNA` | O | O | O | O | 논리 |
| `IFS` | O | O | O | O | 논리 |
| `LAMBDA` | O | O | O | - | 논리 |
| `LET` | O | O | O | - | 논리 |
| `MAKEARRAY` | O | O | O | - | 논리 |
| `MAP` | O | O | O | - | 논리 |
| `NOT` | O | O | O | O | 논리 |
| `OR` | O | O | O | O | 논리 |
| `REDUCE` | O | O | O | - | 논리 |
| `SCAN` | O | O | O | - | 논리 |
| `SWITCH` | O | O | O | O | 논리 |
| `TRUE` | O | O | O | O | 논리 |
| `XOR` | O | O | O | O | 논리 |
| `DAVERAGE` | O | O | O | O | 데이터베이스 |
| `DCOUNT` | O | O | O | O | 데이터베이스 |
| `DCOUNTA` | O | O | O | O | 데이터베이스 |
| `DGET` | O | O | O | O | 데이터베이스 |
| `DMAX` | O | O | O | O | 데이터베이스 |
| `DMIN` | O | O | O | O | 데이터베이스 |
| `DPRODUCT` | O | O | O | O | 데이터베이스 |
| `DSTDEV` | O | O | O | O | 데이터베이스 |
| `DSTDEVP` | O | O | O | O | 데이터베이스 |
| `DSUM` | O | O | O | O | 데이터베이스 |
| `DVAR` | O | O | O | O | 데이터베이스 |
| `DVARP` | O | O | O | O | 데이터베이스 |
| `CUBEKPIMEMBER` | - | - | - | - | 큐브 |
| `CUBEMEMBER` | - | - | - | - | 큐브 |
| `CUBEMEMBERPROPERTY` | - | - | - | - | 큐브 |
| `CUBERANKEDMEMBER` | - | - | - | - | 큐브 |
| `CUBESET` | - | - | - | - | 큐브 |
| `CUBESETCOUNT` | - | - | - | - | 큐브 |
| `CUBEVALUE` | - | - | - | - | 큐브 |
| `CALL` | - | - | - | - | 추가 기능·자동화 |
| `EUROCONVERT` | O | - | O | - | 추가 기능·자동화 |
| `REGISTER.ID` | - | - | - | - | 추가 기능·자동화 |
| `ENCODEURL` | O | O | O | - | 웹 |
| `FILTERXML` | O | - | O | - | 웹 |
| `WEBSERVICE` | - | - | - | - | 웹 |
