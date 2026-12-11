// mmtorust-replaces: graphvizDependence graphvizMatching

use super::*;
use openmodelica_frontend_dump::ExpressionBasics;
use openmodelica_tpl::Tpl;

pub fn graphvizDependence(dae: metamodelica::Ref<BackendDAE::BackendDAE>, suffix: ArcStr) -> Result<()> {
    graphviz(&dae, &suffix, false)
}

pub fn graphvizMatching(dae: metamodelica::Ref<BackendDAE::BackendDAE>, suffix: ArcStr) -> Result<()> {
    graphviz(&dae, &suffix, true)
}

fn graphviz(dae: &BackendDAE::BackendDAE, suffix: &str, matching: bool) -> Result<()> {
    let prefix = &dae.shared.info.fileNamePrefix;
    let kind = if matching { "matching" } else { "dependence" };
    let mut w = W {
        out: String::new(),
        ind: 0,
        start: true,
    };
    w.line("digraph G {");
    w.indent(2, |w| {
        w.text("label=\"");
        w.s(prefix);
        w.text(" [");
        w.s(suffix);
        w.text(" - ");
        w.text(kind);
        w.line("]\";");
        w.line("rankdir=LR;");
        w.blank();
        for (i, syst) in dae.eqs.iter().enumerate() {
            if i > 0 {
                w.blank();
                w.blank();
            }
            w.system(i as i64 + 1, syst, matching)?;
        }
        w.soft_nl();
        Ok(())
    })?;
    w.text("}");
    let mut file = String::with_capacity(prefix.len() + suffix.len() + kind.len() + 6);
    file.push_str(prefix);
    file.push('_');
    file.push_str(suffix);
    file.push('_');
    file.push_str(kind);
    file.push_str(".dot");
    Tpl::textFile(Tpl::stringText(w.out.into()), file.into())
}

/// Writes text with the layout of Tpl: indentation is written before the
/// first text of a line.
struct W {
    out: String,
    ind: usize,
    start: bool,
}

const SPACES: &str = "                                ";

impl W {
    fn system(&mut self, c: i64, syst: &BackendDAE::EqSystem, matching: bool) -> Result<()> {
        self.text("subgraph cluster_");
        self.int(c);
        self.line(" {");
        self.indent(2, |w| {
            w.text("label = \"system #");
            w.int(c);
            w.line("\";");
            w.line("color=white");
            w.blank();
            for (i, var) in BackendVariable::varList(&syst.orderedVars)?.iter().enumerate() {
                if i > 0 {
                    w.nl();
                }
                let state = BackendVariable::isStateVar(var);
                w.text("var");
                w.int(c);
                w.text("_");
                w.int(i as i64 + 1);
                w.text(if state { " [label=\"der(" } else { " [label=\"" });
                w.s(&ExpressionBasics::dumpCrefStr(var.varName.clone())?);
                w.text(if state {
                    ")\", shape=\"box\"]"
                } else {
                    "\", shape=\"box\"]"
                });
            }
            w.soft_nl();
            w.nl();
            for (i, eq) in BackendEquation::equationList(syst.orderedEqs.clone())?
                .iter()
                .enumerate()
            {
                if i > 0 {
                    w.nl();
                }
                w.text("eq");
                w.int(c);
                w.text("_");
                w.int(i as i64 + 1);
                w.text(" [label=\"");
                w.s(&BackendDump::equationString(eq)?);
                w.text("\", shape=\"box\"]");
            }
            w.soft_nl();
            w.nl();
            let ass2 = match &*syst.matching {
                BackendDAE::Matching::MATCHING { ass2, .. } if matching => Some(ass2.borrow()),
                _ => None,
            };
            let mut edges = Edges { c, first: true };
            match (&syst.m, ass2) {
                (Some(m), Some(ass2)) => {
                    for (e, row) in m.borrow().iter().enumerate() {
                        for &v in row.iter() {
                            let matched = ass2.get(e).ok_or("graphvizMatching: equation not in matching")?;
                            if *matched == v {
                                edges.write(w, v, e, "bold");
                            } else if v > 0 {
                                edges.write(w, v, e, "dashed");
                            }
                        }
                    }
                }
                (Some(m), None) => {
                    if matching {
                        w.line("// no matching");
                    }
                    for (e, row) in m.borrow().iter().enumerate() {
                        for &v in row.iter() {
                            if v > 0 {
                                edges.write(w, v, e, "dashed");
                            }
                        }
                    }
                }
                (None, Some(ass2)) => {
                    w.line("// no adjacency matrix");
                    for (e, &v) in ass2.iter().enumerate() {
                        if v > 0 {
                            edges.write(w, v, e, "bold");
                        }
                    }
                }
                (None, None) if matching => {
                    w.line("// no adjacency matrix");
                    w.text("// no matching");
                }
                (None, None) => w.text("// no adjacency matrix"),
            }
            w.soft_nl();
            Ok(())
        })?;
        self.text("}");
        Ok(())
    }

    fn indentation(&mut self) {
        let mut n = self.ind;
        while n > 0 {
            let k = n.min(SPACES.len());
            self.out.push_str(&SPACES[..k]);
            n -= k;
        }
    }

    /// Text without new-line.
    fn text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if self.start {
            self.indentation();
            self.start = false;
        }
        self.out.push_str(s);
    }

    fn nl(&mut self) {
        self.out.push('\n');
        self.start = true;
    }

    fn line(&mut self, s: &str) {
        self.text(s);
        self.nl();
    }

    /// An empty line of template text, which is indented.
    fn blank(&mut self) {
        if self.start {
            self.indentation();
        }
        self.nl();
    }

    fn soft_nl(&mut self) {
        if !self.start {
            self.nl();
        }
    }

    /// Tpl.writeStr: each line of `s` is indented; "\r\n" becomes "\n".
    fn s(&mut self, s: &str) {
        if !s.as_bytes().contains(&b'\n') {
            self.text(s);
            return;
        }
        let mut lines = s.split('\n');
        let mut seg = lines.next().unwrap_or_default();
        for next in lines {
            self.text(seg.strip_suffix('\r').unwrap_or(seg));
            self.nl();
            seg = next;
        }
        self.text(seg);
    }

    fn int(&mut self, i: i64) {
        let mut buf = [0u8; 20];
        let mut n = i.unsigned_abs();
        let mut k = buf.len();
        loop {
            k -= 1;
            buf[k] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if i < 0 {
            k -= 1;
            buf[k] = b'-';
        }
        self.text(std::str::from_utf8(&buf[k..]).unwrap());
    }

    fn indent(&mut self, width: usize, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.ind += width;
        let r = f(self);
        self.ind -= width;
        r
    }
}

/// The edges of system `c`, one per line.
struct Edges {
    c: i64,
    first: bool,
}

impl Edges {
    fn write(&mut self, w: &mut W, var: i32, eq_index: usize, style: &str) {
        if !self.first {
            w.nl();
        }
        self.first = false;
        w.text("var");
        w.int(self.c);
        w.text("_");
        w.int(var as i64);
        w.text(" -> eq");
        w.int(self.c);
        w.text("_");
        w.int(eq_index as i64 + 1);
        w.text(" [style=\"");
        w.text(style);
        w.text("\", arrowhead=\"none\"];");
    }
}
