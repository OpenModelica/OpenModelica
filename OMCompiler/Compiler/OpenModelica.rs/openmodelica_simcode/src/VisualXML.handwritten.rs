// mmtorust-replaces: dumpVis

use super::*;
use openmodelica_frontend_dump::AbsynUtil;
use openmodelica_tpl::Tpl;

pub fn dumpVis(visuals: metamodelica::List<Visualization>, fileName: ArcStr) -> Result<()> {
    let mut xml = Xml {
        out: String::new(),
        indent: 0,
        at_line_start: true,
    };
    xml.text(r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#);
    xml.newline();
    xml.open("visualization");
    xml.newline();
    let dumped = visuals.iter().filter(|vis| match vis {
        Visualization::SHAPE { shapeType, .. } => matches!(&**shapeType, DAE::Exp::SCONST { .. }),
        _ => true,
    });
    xml.lines(dumped, Xml::visualization)?;
    xml.soft_newline();
    xml.close("visualization");
    Tpl::textFile(Tpl::stringText(xml.out.into()), fileName)
}

struct Xml {
    out: String,
    indent: usize,
    at_line_start: bool,
}

impl Xml {
    /// Appends `s`, which has no new-line.
    fn text(&mut self, s: &str) {
        if self.at_line_start && !s.is_empty() {
            const SPACES: &str = "                                ";
            let mut n = self.indent;
            while n > 0 {
                let k = n.min(SPACES.len());
                self.out.push_str(&SPACES[..k]);
                n -= k;
            }
            self.at_line_start = false;
        }
        self.out.push_str(s);
    }

    fn text_lines(&mut self, s: &str) {
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                self.newline();
            }
            self.text(line);
        }
    }

    fn newline(&mut self) {
        self.out.push('\n');
        self.at_line_start = true;
    }

    fn soft_newline(&mut self) {
        if !self.at_line_start {
            self.newline();
        }
    }

    fn open(&mut self, tag: &str) {
        self.text("<");
        self.text(tag);
        self.text(">");
    }

    fn close(&mut self, tag: &str) {
        self.text("</");
        self.text(tag);
        self.text(">");
    }

    fn indented(&mut self, width: usize, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.indent += width;
        let res = f(self);
        self.indent -= width;
        res
    }

    fn lines<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                self.newline();
            }
            f(self, item)?;
        }
        Ok(())
    }

    fn visualization(&mut self, vis: &Visualization) -> Result<()> {
        match vis {
            Visualization::SHAPE {
                ident,
                shapeType,
                T: t,
                r,
                r_shape,
                lengthDir,
                widthDir,
                length,
                width,
                height,
                extra,
                color,
                specularCoeff,
            } => self.object("shape", ident, |x| {
                if let DAE::Exp::SCONST { string } = &**shapeType {
                    x.open("type");
                    x.text_lines(string);
                    x.close("type");
                    x.newline();
                }
                x.vector("T", t.borrow().iter().flatten())?;
                x.vector("r", r.borrow().iter())?;
                x.vector("r_shape", r_shape.borrow().iter())?;
                x.vector("lengthDir", lengthDir.borrow().iter())?;
                x.vector("widthDir", widthDir.borrow().iter())?;
                x.scalar("length", length)?;
                x.scalar("width", width)?;
                x.scalar("height", height)?;
                x.scalar("extra", extra)?;
                x.vector("color", color.borrow().iter())?;
                x.scalar("specCoeff", specularCoeff)
            }),
            Visualization::VECTOR {
                ident,
                T: t,
                r,
                coordinates,
                color,
                specularCoeff,
                quantity,
                headAtOrigin,
                twoHeadedArrow,
            } => self.object("vector", ident, |x| {
                x.vector("T", t.borrow().iter().flatten())?;
                x.vector("r", r.borrow().iter())?;
                x.vector("coordinates", coordinates.borrow().iter())?;
                x.vector("color", color.borrow().iter())?;
                x.scalar("specCoeff", specularCoeff)?;
                x.scalar("quantity", quantity)?;
                x.scalar("headAtOrigin", headAtOrigin)?;
                x.scalar("twoHeadedArrow", twoHeadedArrow)
            }),
            Visualization::SURFACE {
                ident,
                T: t,
                r_0,
                nu,
                nv,
                wireframe,
                multiColored,
                color,
                specularCoeff,
                transparency,
            } => self.object("surface", ident, |x| {
                x.vector("T", t.borrow().iter().flatten())?;
                x.vector("r", r_0.borrow().iter())?;
                x.scalar("nu", nu)?;
                x.scalar("nv", nv)?;
                x.scalar("wireframe", wireframe)?;
                x.scalar("multiColored", multiColored)?;
                x.vector("color", color.borrow().iter())?;
                x.scalar("specCoeff", specularCoeff)?;
                x.scalar("transparency", transparency)
            }),
        }
    }

    fn object(
        &mut self,
        tag: &str,
        ident: &metamodelica::Ref<DAE::ComponentRef>,
        fields: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        self.text("  ");
        self.open(tag);
        self.newline();
        self.indented(6, |x| {
            x.open("ident");
            x.text_lines(&ComponentReferenceBasics::printComponentRefStr(ident)?);
            x.close("ident");
            x.newline();
            fields(x)
        })?;
        self.text("  ");
        self.close(tag);
        Ok(())
    }

    fn vector<'a>(&mut self, tag: &str, exps: impl IntoIterator<Item = &'a metamodelica::Ref<DAE::Exp>>) -> Result<()> {
        self.open(tag);
        self.newline();
        self.indented(4, |x| {
            x.lines(exps, Self::exp)?;
            x.soft_newline();
            Ok(())
        })?;
        self.close(tag);
        self.newline();
        Ok(())
    }

    fn scalar(&mut self, tag: &str, exp: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
        self.open(tag);
        self.exp(exp)?;
        self.close(tag);
        self.newline();
        Ok(())
    }

    fn printed(&mut self, tag: &str, exp: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
        self.open(tag);
        self.text_lines(&ExpressionBasics::printExpStr(exp.clone())?);
        self.close(tag);
        Ok(())
    }

    fn op(&mut self, op: &DAE::Operator) {
        self.open("op");
        self.text(operator_name(op));
        self.close("op");
        self.newline();
    }

    fn unary(&mut self, tag: &str, op: &DAE::Operator, exp: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
        self.open(tag);
        self.newline();
        self.indented(4, |x| Ok(x.op(op)))?;
        self.exp(exp)?;
        self.soft_newline();
        self.close(tag);
        Ok(())
    }

    fn exp(&mut self, exp: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
        match &**exp {
            DAE::Exp::ENUM_LITERAL { index, .. } => {
                self.open("enum");
                self.text(&index.to_string());
                self.close("enum");
            }
            DAE::Exp::BCONST { .. } => self.printed("bconst", exp)?,
            DAE::Exp::CREF { .. } => self.printed("cref", exp)?,
            DAE::Exp::BINARY { exp1, operator, exp2 } => {
                self.open("binary");
                self.newline();
                self.exp(exp1)?;
                self.soft_newline();
                self.indented(4, |x| Ok(x.op(operator)))?;
                self.exp(exp2)?;
                self.soft_newline();
                self.close("binary");
            }
            DAE::Exp::UNARY { operator, exp } => self.unary("unary", operator, exp)?,
            DAE::Exp::LBINARY { exp1, operator, exp2 } => {
                self.open("lbinary");
                self.newline();
                self.indented(4, |x| {
                    x.exp(exp1)?;
                    x.soft_newline();
                    x.op(operator);
                    x.exp(exp2)?;
                    x.soft_newline();
                    Ok(())
                })?;
                self.close("lbinary");
            }
            DAE::Exp::LUNARY { operator, exp } => self.unary("lunary", operator, exp)?,
            DAE::Exp::RELATION {
                exp1, operator, exp2, ..
            } => {
                self.open("relation");
                self.newline();
                self.indented(4, |x| {
                    x.scalar("exp1", exp1)?;
                    x.op(operator);
                    x.scalar("exp2", exp2)
                })?;
                self.close("relation");
            }
            DAE::Exp::IFEXP {
                expCond,
                expThen,
                expElse,
            } => {
                self.open("ifexp");
                self.newline();
                self.indented(4, |x| {
                    x.scalar("cond", expCond)?;
                    x.scalar("then", expThen)?;
                    x.scalar("else", expElse)
                })?;
                self.close("ifexp");
            }
            DAE::Exp::CALL { path, expLst, .. } => {
                self.open("call");
                self.newline();
                self.indented(4, |x| {
                    x.open("path");
                    x.text_lines(&AbsynUtil::pathString(path.clone(), literal!("."), true, false)?);
                    x.close("path");
                    x.newline();
                    x.open("expLst");
                    x.lines(expLst, Self::exp)?;
                    x.close("expLst");
                    x.newline();
                    Ok(())
                })?;
                self.close("call");
            }
            _ => self.printed("exp", exp)?,
        }
        Ok(())
    }
}

fn operator_name(op: &DAE::Operator) -> &'static str {
    use DAE::Operator::*;
    match op {
        ADD { .. } => "add",
        SUB { .. } => "sub",
        MUL { .. } => "mul",
        DIV { .. } => "div",
        POW { .. } => "pow",
        UMINUS { .. } => "uminus",
        UMINUS_ARR { .. } => "uminus_arr",
        ADD_ARR { .. } => "add_arr",
        SUB_ARR { .. } => "sub_arr",
        MUL_ARR { .. } => "mul_arr",
        DIV_ARR { .. } => "siv_arr",
        MUL_ARRAY_SCALAR { .. } => "mul_array_scalar",
        ADD_ARRAY_SCALAR { .. } => "add_array_scalar",
        SUB_SCALAR_ARRAY { .. } => "sub_scalar_array",
        MUL_SCALAR_PRODUCT { .. } => "mul_scalar_product",
        MUL_MATRIX_PRODUCT { .. } => "mul_matrix_product",
        DIV_ARRAY_SCALAR { .. } => "div_array_scalar",
        DIV_SCALAR_ARRAY { .. } => "siv_scalar_array",
        POW_ARRAY_SCALAR { .. } => "pow_array_scalar",
        POW_SCALAR_ARRAY { .. } => "pow_scalar_array",
        POW_ARR { .. } => "pow_arr",
        POW_ARR2 { .. } => "por_arr2",
        AND { .. } => "and",
        OR { .. } => "or",
        NOT { .. } => "not",
        LESS { .. } => "less",
        LESSEQ { .. } => "lesseq",
        GREATER { .. } => "greater",
        GREATEREQ { .. } => "greatereq",
        EQUAL { .. } => "equal",
        NEQUAL { .. } => "nequal",
        USERDEFINED { .. } => "userdefined",
    }
}
