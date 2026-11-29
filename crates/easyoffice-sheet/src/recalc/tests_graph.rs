use super::*;
use crate::recalc::RecalcSession;
use crate::WorkbookEngine;
use std::time::Instant;

#[inline]
fn pcc(r: u32, c: u32) -> PackedCellCoordinate {
    PackedCellCoordinate::new(r, c).expect("valid coord")
}

#[test]
fn single_and_batch_register_and_unregister_match_identically() {
    let mut g_single = DepGraph::default();
    let mut g_batch = DepGraph::default();

    let rect = Ref::Rect {
        sheet: 0,
        r0: 1,
        r1: 100,
        c0: 0,
        c1: 5,
    };
    let a1 = pcc(0, 0);
    let cell_ref = Ref::Cell {
        sheet: 0,
        coord: a1,
    };

    let mut pairs = Vec::new();
    for i in 0..200u32 {
        let coord = pcc(i + 1, 8);
        let vs = g_single.add_vertex(0, coord);
        let vb = g_batch.add_vertex(0, coord);
        assert_eq!(vs, vb);
        let refs = [rect, cell_ref];
        g_single.register(vs, &refs);
        pairs.push((rect, vb));
        pairs.push((cell_ref, vb));
    }
    g_batch.register_batch(&mut pairs);

    let mut dirty_s = IdSet::default();
    let mut dirty_b = IdSet::default();
    g_single.mark_dependents(&[(0, a1)], &mut dirty_s);
    g_batch.mark_dependents(&[(0, a1)], &mut dirty_b);
    assert_eq!(dirty_s.to_vec(), dirty_b.to_vec());
    assert_eq!(dirty_s.len(), 200);

    let mut rect_s = IdSet::default();
    let mut rect_b = IdSet::default();
    g_single.mark_dependents(&[(0, pcc(50, 3))], &mut rect_s);
    g_batch.mark_dependents(&[(0, pcc(50, 3))], &mut rect_b);
    assert_eq!(rect_s.to_vec(), (0..200).collect::<Vec<_>>());
    assert_eq!(rect_b.to_vec(), (0..200).collect::<Vec<_>>());

    let mut unreg_pairs = Vec::new();
    for i in 0..200u32 {
        g_single.unregister(i, &[rect, cell_ref]);
        g_single.remove_vertex(i);
        unreg_pairs.push((rect, i));
        unreg_pairs.push((cell_ref, i));
    }
    g_batch.unregister_batch(&mut unreg_pairs);
    for i in 0..200u32 {
        g_batch.remove_vertex(i);
    }
    assert_eq!(g_single.edge_count(), 0);
    assert_eq!(g_batch.edge_count(), 0);
    assert_eq!(g_single.heap_bytes_estimate(), 0);
    assert_eq!(g_batch.heap_bytes_estimate(), 0);
}

#[test]
fn wide_column_and_whole_row_ranges_index_and_prune_without_tile_blowup() {
    let mut g = DepGraph::default();
    let wide_col = Ref::Rect {
        sheet: 0,
        r0: 0,
        r1: 1_048_575,
        c0: 0,
        c1: 1,
    };
    let wide_sheet = Ref::Rect {
        sheet: 0,
        r0: 100,
        r1: 200,
        c0: 0,
        c1: 16_383,
    };
    let v0 = g.add_vertex(0, pcc(0, 10));
    let v1 = g.add_vertex(0, pcc(1, 10));
    g.register(v0, &[wide_col]);
    g.register(v1, &[wide_sheet]);

    let mut dirty = IdSet::default();
    g.mark_dependents(&[(0, pcc(900_000, 1))], &mut dirty);
    assert_eq!(dirty.to_vec(), vec![v0]);

    dirty.clear();
    g.mark_dependents(&[(0, pcc(150, 10_000))], &mut dirty);
    assert_eq!(dirty.to_vec(), vec![v1]);

    dirty.clear();
    g.mark_dependents(&[(0, pcc(150, 0))], &mut dirty);
    assert_eq!(dirty.to_vec(), vec![v0, v1]);
}

#[test]
fn adversarial_huge_coordinate_gaps_and_dense_diamond_and_cycle_detection() {
    let mut g = DepGraph::default();
    let v0 = g.add_vertex(0, pcc(1_048_500, 16_300));
    let v1 = g.add_vertex(0, pcc(500_000, 8_000));
    let v2 = g.add_vertex(3, pcc(0, 0));
    g.register(
        v1,
        &[Ref::Cell {
            sheet: 0,
            coord: pcc(1_048_500, 16_300),
        }],
    );
    g.register(
        v2,
        &[Ref::Rect {
            sheet: 0,
            r0: 499_990,
            r1: 500_010,
            c0: 7_990,
            c1: 8_010,
        }],
    );
    assert!(!g.detect_cycle().unwrap());

    let mut dirty = IdSet::default();
    let mut scratch = Vec::new();
    g.expand_dirty(&[(0, pcc(1_048_500, 16_300))], &mut dirty, &mut scratch);
    assert_eq!(dirty.to_vec(), vec![v1, v2]);

    g.register(
        v0,
        &[Ref::Cell {
            sheet: 3,
            coord: pcc(0, 0),
        }],
    );
    assert!(g.detect_cycle().unwrap());

    dirty.clear();
    g.expand_dirty(&[(0, pcc(1_048_500, 16_300))], &mut dirty, &mut scratch);
    assert_eq!(dirty.to_vec(), vec![v0, v1, v2]);

    let mut dag = DepGraph::default();
    let mut layers = Vec::new();
    for layer in 0..20u32 {
        let mut row = Vec::new();
        for col in 0..10u32 {
            let v = dag.add_vertex(0, pcc(layer, col));
            row.push(v);
            if layer > 0 {
                let refs: Vec<Ref> = (0..10u32)
                    .map(|pc| Ref::Cell {
                        sheet: 0,
                        coord: pcc(layer - 1, pc),
                    })
                    .collect();
                dag.register(v, &refs);
            }
        }
        layers.push(row);
    }
    assert!(!dag.detect_cycle().unwrap());
    let mut d = IdSet::default();
    let mut s = Vec::new();
    dag.expand_dirty(&[(0, pcc(0, 0))], &mut d, &mut s);
    assert_eq!(d.len(), 190);

    // Shared-range cycle discovered via non-cyclic sibling inside the same rectangle:
    // v0 (A1) -> R(A1:A2) -> v2 (B1) -> v1 (A2) -> R(A1:A2) -> v2.
    let mut shared = DepGraph::default();
    let sv0 = shared.add_vertex(0, pcc(0, 0));
    let sv1 = shared.add_vertex(0, pcc(1, 0));
    let sv2 = shared.add_vertex(0, pcc(0, 1));
    let shared_rect = Ref::Rect {
        sheet: 0,
        r0: 0,
        r1: 1,
        c0: 0,
        c1: 0,
    };
    shared.register(sv2, &[shared_rect]);
    shared.register(
        sv1,
        &[Ref::Cell {
            sheet: 0,
            coord: pcc(0, 1),
        }],
    );
    let _ = sv0;
    assert!(shared.detect_cycle().unwrap());
}

#[test]
fn fail_closed_on_vertex_and_edge_graph_limits() {
    let mut g = DepGraph {
        cell_edge_count: MAX_GRAPH_EDGES,
        ..Default::default()
    };
    let v = g.add_vertex(0, pcc(0, 0));
    let err = g
        .try_register(
            v,
            &[Ref::Cell {
                sheet: 0,
                coord: pcc(1, 0),
            }],
        )
        .unwrap_err();
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));

    let mut full_slots = DepGraph::default();
    full_slots.vertices.resize(
        MAX_GRAPH_VERTICES,
        VertexSlot {
            sheet: 0,
            coord: pcc(0, 0),
            live: true,
        },
    );
    let verr = full_slots.try_add_vertex(1, pcc(0, 0)).unwrap_err();
    assert!(matches!(verr, EasyOfficeError::ResourceBudgetExceeded(_)));
}

#[test]
fn cell_metadata_only_and_single_cell_range_collapse_avoid_spurious_edges_and_cycles() {
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("S");
    wb.set_cell("S", "A1", "=B1+1").unwrap();
    wb.set_cell("S", "B1", "=CELL(\"address\", A1)").unwrap();
    wb.set_cell("S", "C1", "=SUM(A1:A1)").unwrap();

    let mut g = DepGraph::default();
    let mut refs = Vec::new();
    for (idx, coord) in [(0, pcc(0, 0)), (1, pcc(0, 1)), (2, pcc(0, 2))] {
        let _ = idx;
        let v = g.add_vertex(0, coord);
        let ast = wb.sheets()[0]
            .compiled_asts
            .get(&coord)
            .and_then(|r| r.as_ref().ok())
            .expect("compiled ast");
        collect_refs(&wb, 0, ast, &mut refs);
        g.register(v, &refs);
    }

    assert!(
        !g.detect_cycle().unwrap(),
        "CELL(\"address\", A1) reads only metadata and must not form a dependency cycle"
    );
    assert_eq!(
        g.range_count(),
        0,
        "1x1 range A1:A1 must collapse to Ref::Cell without allocating RangeIndex entries"
    );
}

#[test]
fn dep_graph_heap_bytes_estimate_matches_exact_traversal_across_random_edits_and_rollbacks() {
    let mut g = DepGraph::default();
    let mut active: Vec<(u32, Vec<Ref>)> = Vec::new();
    let mut rng = 0x517c_c1b7_2722_0a95u64;

    for step in 0..600u32 {
        rng = rng
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        if (rng & 3) == 0 && !active.is_empty() {
            let pick = ((rng >> 32) as usize) % active.len();
            let (v, refs) = active.swap_remove(pick);
            g.unregister(v, &refs);
            g.remove_vertex(v);
        } else {
            let coord = pcc(step + 1, (step % 50) + 1);
            let v = g.add_vertex(0, coord);
            let hub_cell = Ref::Cell {
                sheet: 0,
                coord: pcc(0, 0),
            };
            let local_cell = Ref::Cell {
                sheet: 0,
                coord: pcc((step % 17) + 1, 0),
            };
            let rect = if (step % 5) == 0 {
                Ref::Rect {
                    sheet: 0,
                    r0: 10,
                    r1: 20,
                    c0: 0,
                    c1: 24,
                }
            } else {
                Ref::Rect {
                    sheet: 0,
                    r0: (step % 40) * 10,
                    r1: (step % 40) * 10 + 150,
                    c0: step % 5,
                    c1: step % 5 + 1,
                }
            };
            let refs = vec![hub_cell, local_cell, rect];
            if (step % 7) == 0 {
                let mut pairs = vec![(hub_cell, v), (local_cell, v), (rect, v)];
                g.register_batch(&mut pairs);
            } else {
                g.register(v, &refs);
            }
            active.push((v, refs));
        }
        assert_eq!(g.heap_bytes_estimate(), g.exact_heap_bytes_estimate());
    }

    // Fail-closed batch error on fresh cell key must not leak an empty DepBucket.
    let before_cells = g.cell_deps.len();
    let mut bad_batch = vec![(
        Ref::Cell {
            sheet: 7,
            coord: pcc(123, 45),
        },
        MAX_VERTEX_ID,
    )];
    assert!(matches!(
        g.try_register_batch(&mut bad_batch),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    assert_eq!(g.cell_deps.len(), before_cells);
    assert_eq!(g.heap_bytes_estimate(), g.exact_heap_bytes_estimate());

    for (v, refs) in active {
        g.unregister(v, &refs);
        g.remove_vertex(v);
        assert_eq!(g.heap_bytes_estimate(), g.exact_heap_bytes_estimate());
    }
    assert_eq!(g.heap_bytes_estimate(), 0);
}

#[ignore]
#[test]
fn bench_q3_dep_unregister_release() {
    let mut g = DepGraph::default();
    let n_cells = 10_000u32;
    let rect = Ref::Rect {
        sheet: 0,
        r0: 0,
        r1: 99,
        c0: 0,
        c1: 0,
    };
    let cell_ref = Ref::Cell {
        sheet: 0,
        coord: pcc(0, 0),
    };
    let mut pairs = Vec::with_capacity((n_cells as usize) * 2);
    for i in 0..n_cells {
        let v = g.add_vertex(0, pcc(i, 2));
        pairs.push((rect, v));
        pairs.push((cell_ref, v));
    }
    g.register_batch(&mut pairs);
    let count = pairs.len();

    let t0 = Instant::now();
    g.unregister_batch(&mut pairs);
    let batch_ms = t0.elapsed().as_secs_f64() * 1_000.0;

    let mut wb = WorkbookEngine::new();
    wb.add_sheet("Sheet1");
    wb.set_cell("Sheet1", "A1", "1".to_string()).unwrap();
    let mut edits = Vec::with_capacity(n_cells as usize);
    for row in 2..=(n_cells + 1) {
        wb.set_cell("Sheet1", &format!("B{row}"), "=A1+1".to_string())
            .unwrap();
        edits.push(crate::recalc::CellChange {
            sheet: "Sheet1".to_string(),
            coord: pcc(row - 1, 1),
            raw: String::new(),
        });
    }
    let mut session = RecalcSession::new(wb).unwrap();
    let t1 = Instant::now();
    session.apply(&edits).unwrap();
    let apply_ms = t1.elapsed().as_secs_f64() * 1_000.0;

    println!(
        "bench_q3_dep_unregister_release: unregister_batch({count})={batch_ms:.3} ms, apply_clear({n_cells})={apply_ms:.3} ms"
    );
}
