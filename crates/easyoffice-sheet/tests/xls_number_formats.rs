//! An XLS workbook's number formats (`XF` format index and `FORMAT` records) reach the formatter
//! (PD-235) and match ECMA-376 / MS-XLS display rules.

use easyoffice_formats::{resolve_code, LegacyOle2Codec, Ole2ContainerCodec, SheetStyling};
use easyoffice_sheet::format_cell_value;

type Cells = Vec<(u32, u32, String)>;

enum BiffCell<'a> {
    Number {
        row: u16,
        col: u16,
        xf: u16,
        val: f64,
    },
    Label {
        row: u16,
        col: u16,
        xf: u16,
        text: &'a str,
    },
}

fn push_rec(out: &mut Vec<u8>, opcode: u16, data: &[u8]) {
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(data);
}

fn push_bof(out: &mut Vec<u8>, substream_dt: u16) {
    let mut d = [0u8; 16];
    d[0..2].copy_from_slice(&0x0600u16.to_le_bytes()); // BIFF8
    d[2..4].copy_from_slice(&substream_dt.to_le_bytes());
    push_rec(out, 0x0809, &d);
}

fn push_unicode_str(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u16).to_le_bytes());
    out.push(0x01); // UTF-16LE
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

/// Builds a synthetic MS-XLS BIFF8 OLE2 workbook with custom `FORMAT` (`0x041E`) records,
/// `XF` (`0x00E0`) styles (`1..=xf_ifmts.len()`), and numeric/label cells in `Workbook`.
fn build_xls_bytes(formats: &[(u16, &str)], xf_ifmts: &[u16], cells: &[BiffCell<'_>]) -> Vec<u8> {
    let mut wb = Vec::with_capacity(1024);
    push_bof(&mut wb, 0x0005); // workbook globals
    push_rec(&mut wb, 0x0022, &0u16.to_le_bytes()); // DATEMODE = 1900

    // Default FONT (0x0031) at font index 0.
    let mut font = vec![0u8; 14];
    font[0..2].copy_from_slice(&200u16.to_le_bytes()); // dyHeight = 10 pt
    font[4..6].copy_from_slice(&0x7FFFu16.to_le_bytes()); // icv = automatic
    let calibri: Vec<u16> = "Calibri".encode_utf16().collect();
    font.push(calibri.len() as u8);
    font.push(0x01);
    for u in calibri {
        font.extend_from_slice(&u.to_le_bytes());
    }
    push_rec(&mut wb, 0x0031, &font);

    for &(ifmt, code) in formats {
        let mut f = Vec::with_capacity(8 + code.len() * 2);
        f.extend_from_slice(&ifmt.to_le_bytes());
        push_unicode_str(&mut f, code);
        push_rec(&mut wb, 0x041E, &f);
    }

    push_rec(&mut wb, 0x00E0, &[0u8; 20]); // XF 0 default style
    for &ifmt in xf_ifmts {
        let mut xf = [0u8; 20];
        xf[2..4].copy_from_slice(&ifmt.to_le_bytes());
        push_rec(&mut wb, 0x00E0, &xf);
    }

    let sheet_name = "Sheet1";
    let mut bs = Vec::with_capacity(16);
    bs.extend_from_slice(&0u32.to_le_bytes());
    bs.extend_from_slice(&0u16.to_le_bytes());
    bs.push(sheet_name.len() as u8);
    bs.push(0x00);
    bs.extend_from_slice(sheet_name.as_bytes());
    let boundsheet_pos_field = wb.len() + 4;
    push_rec(&mut wb, 0x0085, &bs);
    push_rec(&mut wb, 0x000A, &[]); // EOF

    let sheet_bof_off = wb.len() as u32;
    wb[boundsheet_pos_field..boundsheet_pos_field + 4]
        .copy_from_slice(&sheet_bof_off.to_le_bytes());

    push_bof(&mut wb, 0x0010); // worksheet
    for cell in cells {
        match *cell {
            BiffCell::Number { row, col, xf, val } => {
                let mut d = Vec::with_capacity(14);
                d.extend_from_slice(&row.to_le_bytes());
                d.extend_from_slice(&col.to_le_bytes());
                d.extend_from_slice(&xf.to_le_bytes());
                d.extend_from_slice(&val.to_le_bytes());
                push_rec(&mut wb, 0x0203, &d);
            }
            BiffCell::Label { row, col, xf, text } => {
                let mut d = Vec::with_capacity(10 + text.len() * 2);
                d.extend_from_slice(&row.to_le_bytes());
                d.extend_from_slice(&col.to_le_bytes());
                d.extend_from_slice(&xf.to_le_bytes());
                push_unicode_str(&mut d, text);
                push_rec(&mut wb, 0x0204, &d);
            }
        }
    }
    push_rec(&mut wb, 0x000A, &[]);
    Ole2ContainerCodec::pack(&[("Workbook".to_string(), wb)]).unwrap()
}

fn open_bytes(bytes: &[u8]) -> (Cells, SheetStyling) {
    let (mut sheets, mut stylings) = LegacyOle2Codec::unpack_xls_with_styling(bytes).unwrap();
    (sheets.remove(0).1, stylings.remove(0).1)
}

fn shown(cells: &Cells, styling: &SheetStyling, row: u32, col: u32) -> Option<String> {
    let raw = &cells.iter().find(|(r, c, _)| (*r, *c) == (row, col))?.2;
    let code = resolve_code(styling.cells.get(&(row, col))?.num_fmt, &styling.num_fmts)?;
    format_cell_value(code, raw).map(|f| f.text)
}

#[test]
fn dates_in_the_user_defined_and_built_in_formats() {
    let formats = [
        (164, "yyyy-mm-dd"),
        (165, "dddd, mmmm d, yyyy"),
        (166, "dd/mm/yy"),
        (167, "m/d/yy"),
    ];
    let xf_ifmts = [15, 167, 164, 165, 166]; // XF 1 uses built-in 15 ("d-mmm-yy")
    let cells = [
        BiffCell::Number {
            row: 0,
            col: 1,
            xf: 1,
            val: 39304.0,
        },
        BiffCell::Number {
            row: 1,
            col: 1,
            xf: 2,
            val: 39304.0,
        },
        BiffCell::Number {
            row: 2,
            col: 1,
            xf: 3,
            val: 39304.0,
        },
        BiffCell::Number {
            row: 3,
            col: 1,
            xf: 4,
            val: 39304.0,
        },
        BiffCell::Number {
            row: 4,
            col: 1,
            xf: 5,
            val: 39304.0,
        },
    ];
    let (cells, styling) = open_bytes(&build_xls_bytes(&formats, &xf_ifmts, &cells));
    let column: Vec<_> = (0..5).map(|r| shown(&cells, &styling, r, 1)).collect();
    assert_eq!(
        column,
        [
            Some("10-Aug-07".to_string()),
            Some("8/10/07".to_string()),
            Some("2007-08-10".to_string()),
            Some("Friday, August 10, 2007".to_string()),
            Some("10/08/07".to_string()),
        ]
    );
}

#[test]
fn a_number_with_one_digit_after_the_point() {
    let bytes = build_xls_bytes(
        &[(164, "0.0")],
        &[164],
        &[BiffCell::Number {
            row: 0,
            col: 0,
            xf: 1,
            val: 1.25,
        }],
    );
    let (cells, styling) = open_bytes(&bytes);
    assert_eq!(shown(&cells, &styling, 0, 0).as_deref(), Some("1.3"));
}

#[test]
fn thousands_and_millions_codes_match_spec_output() {
    // Independent ECMA-376 / MS-XLS §2.4.126 trailing-comma scaling & display matrix.
    const CASES: &[(u16, &str, f64, &str)] = &[
        (1, "0,", 1234.0, "1"),
        (2, "0,", 1500.0, "2"),
        (3, "0,", 499.0, "0"),
        (4, "0,", -1500.0, "-2"),
        (5, "0.0,", 1250.0, "1.3"),
        (6, "0.00,", 1234.0, "1.23"),
        (7, "#,##0,", 1_234_567.0, "1,235"),
        (8, "#,##0,", 999_400.0, "999"),
        (9, "#,##0,", 999_600.0, "1,000"),
        (10, "#,##0.0,", 1_234_567.0, "1,234.6"),
        (11, "0,,", 1_500_000.0, "2"),
        (12, "0,,", 499_999.0, "0"),
        (13, "0.0,,", 2_550_000.0, "2.6"),
        (14, "0.00,,", 12_345_678.0, "12.35"),
        (15, "#,##0,,", 1_234_567_890.0, "1,235"),
        (16, "0,\" K\"", 42_000.0, "42 K"),
        (17, "0.0,,\" M\"", 3_750_000.0, "3.8 M"),
        (18, "$#,##0,", 150_000.0, "$150"),
        (19, "#,##0,;(#,##0,)", -45_600.0, "(46)"),
        (20, "#,##0,,;(#,##0,,);\"-\"", 0.0, "-"),
        (21, "0.0,,,", 1_500_000_000.0, "1.5"),
        (22, "#,##0.00,", -98_765.0, "-98.77"),
        (23, "0%", 0.256, "26%"),
        (24, "0.00E+00", 12345.0, "1.23E+04"),
    ];

    let formats: Vec<(u16, &str)> = CASES
        .iter()
        .enumerate()
        .map(|(i, (_, code, _, _))| (164 + i as u16, *code))
        .collect();
    let xf_ifmts: Vec<u16> = formats.iter().map(|&(id, _)| id).collect();
    let mut cells = Vec::with_capacity(CASES.len() * 2);
    for (i, &(row, _, val, expected)) in CASES.iter().enumerate() {
        let xf = (i + 1) as u16;
        cells.push(BiffCell::Number {
            row,
            col: 1,
            xf,
            val,
        });
        cells.push(BiffCell::Label {
            row,
            col: 2,
            xf: 0,
            text: expected,
        });
    }

    let (parsed_cells, styling) = open_bytes(&build_xls_bytes(&formats, &xf_ifmts, &cells));
    let text = |row: u32, col: u32| {
        parsed_cells
            .iter()
            .find(|(r, c, _)| (*r, *c) == (row, col))
            .map(|(_, _, v)| v.clone())
    };
    let mut compared = 0;
    for &(row, _, _, _) in CASES {
        let r = u32::from(row);
        let expected = text(r, 2).unwrap();
        assert_eq!(
            shown(&parsed_cells, &styling, r, 1),
            Some(expected),
            "row {r}"
        );
        compared += 1;
    }
    assert!(compared >= 20, "{compared}");
}
