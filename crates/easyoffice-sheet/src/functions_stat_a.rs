//! OpenFormula 1.3 §6.18 "A" statistical evaluators (`MAXA`, `MINA`, `STDEVA`, `STDEVPA`,
//! `VARA`, `VARPA`) using single-pass Welford accumulation (zero heap sample storage).
//!
//! Range/array cells map text to `0.0`, booleans to `1.0`/`0.0`, and ignore blanks; direct
//! scalar arguments coerce numeric text or return `#VALUE!`.

use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError as E, SheetEngine};

type Fallible<T> = Result<T, E>;

struct StatAState {
    count: usize,
    mean: f64,
    m2: f64,
    min: f64,
    max: f64,
}

impl StatAState {
    fn new() -> Self {
        Self {
            count: 0,
            mean: 0.0,
            m2: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }

    #[inline]
    fn push(&mut self, x: f64) {
        self.count += 1;
        self.min = self.min.min(x);
        self.max = self.max.max(x);
        let d1 = x - self.mean;
        self.mean += d1 / (self.count as f64);
        let d2 = x - self.mean;
        self.m2 += d1 * d2;
    }
}

impl SheetEngine {
    pub(crate) fn eval_stat_a_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<V> {
        if args.is_empty() {
            return Err(E::Value);
        }
        let mut st = StatAState::new();
        for arg in args {
            if self.extract_streaming_range_ctx(arg, ctx, depth)?.is_some()
                || crate::array_class::needs_array(arg)
            {
                self.visit_args_streaming(std::slice::from_ref(arg), ctx, depth, |v| match v {
                    V::Error(e) => Err(e),
                    V::Empty => Ok(()),
                    V::Number(n) => {
                        if !n.is_finite() {
                            return Err(E::Num);
                        }
                        st.push(n);
                        Ok(())
                    }
                    V::Boolean(b) => {
                        st.push(f64::from(u8::from(b)));
                        Ok(())
                    }
                    V::Text(_) => {
                        st.push(0.0);
                        Ok(())
                    }
                })?;
            } else if matches!(arg.peeled(), Expr::Missing) {
                st.push(0.0);
            } else {
                match self.eval_arg_val(arg, ctx, depth)? {
                    V::Error(e) => return Err(e),
                    V::Empty => {}
                    V::Number(n) => {
                        if !n.is_finite() {
                            return Err(E::Num);
                        }
                        st.push(n);
                    }
                    V::Boolean(b) => st.push(f64::from(u8::from(b))),
                    V::Text(s) => st.push(crate::coercion::coerce_to_number(&V::Text(s))?),
                }
            }
        }

        let res = match name {
            "MAXA" => {
                if st.count == 0 {
                    0.0
                } else {
                    st.max
                }
            }
            "MINA" => {
                if st.count == 0 {
                    0.0
                } else {
                    st.min
                }
            }
            "VARA" => {
                if st.count < 2 {
                    return Err(E::DivByZero);
                }
                st.m2 / ((st.count - 1) as f64)
            }
            "VARPA" => {
                if st.count == 0 {
                    return Err(E::DivByZero);
                }
                st.m2 / (st.count as f64)
            }
            "STDEVA" => {
                if st.count < 2 {
                    return Err(E::DivByZero);
                }
                (st.m2 / ((st.count - 1) as f64)).sqrt()
            }
            "STDEVPA" => {
                if st.count == 0 {
                    return Err(E::DivByZero);
                }
                (st.m2 / (st.count as f64)).sqrt()
            }
            _ => return Err(E::Name),
        };
        Ok(V::Number(res))
    }
}
