// mmtorust-replaces: dumpExpStr dumpCrefStr dumpSubscriptStr
// mmtorust-exports: ExpPrinter

use super::*;
use crate::{ClassInfUtil, TypesDump};
use metamodelica::Ref;
use openmodelica_ast::Absyn;
use openmodelica_tpl::Tpl;
use openmodelica_util::{Config, Flags, System};

pub fn dumpExpStr(exp: Ref<DAE::Exp>, stringDelimiter: ArcStr) -> Result<ArcStr> {
    let mut out = String::new();
    ExpPrinter::new()?.dumper(&mut out).exp(&exp, &stringDelimiter)?;
    Ok(out.into())
}

pub fn dumpCrefStr(cref: Ref<DAE::ComponentRef>) -> Result<ArcStr> {
    let mut out = String::new();
    ExpPrinter::new()?.dumper(&mut out).cref(&cref)?;
    Ok(out.into())
}

pub fn dumpSubscriptStr(subscript: Ref<DAE::Subscript>) -> Result<ArcStr> {
    let mut out = String::new();
    ExpPrinter::new()?.dumper(&mut out).subscript(&subscript)?;
    Ok(out.into())
}

/// Prints expressions into the text of a larger printer, such as
/// DAEDump.handwritten.rs. The flags are read once.
#[derive(Clone, Copy)]
pub struct ExpPrinter {
    typeinfo: bool,
    modelica_output: bool,
}

impl ExpPrinter {
    pub fn new() -> Result<Self> {
        Ok(Self {
            typeinfo: Config::typeinfo()?,
            modelica_output: Flags::getConfigBool(Flags::MODELICA_OUTPUT.clone())?,
        })
    }

    /// Writes `exp` with string literals in double quotes.
    pub fn exp(self, out: &mut String, exp: &Ref<DAE::Exp>) -> Result<()> {
        self.dumper(out).exp(exp, QUOTE)
    }

    pub fn path(self, out: &mut String, path: &Absyn::Path) {
        self.dumper(out).path(path)
    }

    fn dumper(self, out: &mut String) -> Dumper<'_> {
        Dumper {
            out,
            typeinfo: self.typeinfo,
            modelica_output: self.modelica_output,
        }
    }
}

const QUOTE: &str = "\"";

fn error<T>(msg: &'static str) -> Result<T> {
    Tpl::addTemplateError(ArcStr::from(msg))?;
    Err(msg)
}

struct Dumper<'a> {
    out: &'a mut String,
    typeinfo: bool,
    modelica_output: bool,
}

impl Dumper<'_> {
    fn push(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn int(&mut self, i: i32) {
        self.push(itoa::Buffer::new().format(i));
    }

    fn unparse_type(&mut self, ty: &Ref<DAE::Type>) -> Result<()> {
        self.push(&TypesDump::unparseType(ty.clone())?);
        Ok(())
    }

    /// Writes the items with `sep` in between; an item that writes nothing is
    /// left out together with its separator, as in a Susan iteration.
    fn list<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: &str,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        let mut first = true;
        for item in items {
            let mark = self.out.len();
            if !first {
                self.push(sep);
            }
            let start = self.out.len();
            f(self, item)?;
            if self.out.len() == start {
                self.out.truncate(mark);
            } else {
                first = false;
            }
        }
        Ok(())
    }

    fn exps(&mut self, exps: &metamodelica::List<Ref<DAE::Exp>>, delim: &str) -> Result<()> {
        self.list(exps, ", ", |d, e| d.exp(e, delim))
    }

    fn call(
        &mut self,
        prefix: &str,
        path: &Ref<Absyn::Path>,
        args: &metamodelica::List<Ref<DAE::Exp>>,
        delim: &str,
    ) -> Result<()> {
        self.push(prefix);
        self.path_no_qual(path);
        self.push("(");
        self.exps(args, delim)?;
        self.push(")");
        Ok(())
    }

    fn exp(&mut self, exp: &Ref<DAE::Exp>, delim: &str) -> Result<()> {
        use DAE::Exp as E;
        match &**exp {
            E::ICONST { integer } => self.int(*integer),
            E::RCONST { real } => self.push(&realString(*real)),
            E::SCONST { string } => {
                self.push(delim);
                System::escape_into(self.out, string, false);
                self.push(delim);
            }
            E::BCONST { bool } => self.push(if *bool { "true" } else { "false" }),
            E::CLKCONST { clk } => self.clock_kind(clk, delim)?,
            E::ENUM_LITERAL { name, index } => {
                if self.typeinfo {
                    self.push("/* ");
                    self.int(*index);
                    self.push(" */");
                }
                self.path(name);
            }
            E::CREF { componentRef, ty } => {
                if self.typeinfo {
                    self.push("/*");
                    self.unparse_type(ty)?;
                    self.push("*/ ");
                }
                self.cref(componentRef)?;
            }
            E::BINARY { exp1, operator, exp2 } => {
                let op = self.bin_op(operator)?;
                self.binary(exp, exp1, op, exp2)?;
            }
            E::UNARY { operator, exp: e } => {
                let op = match operator {
                    DAE::Operator::UMINUS { .. } | DAE::Operator::UMINUS_ARR { .. } => "-",
                    DAE::Operator::ADD { .. } => "+",
                    _ => return error("ExpressionDumpTpl.dumpUnaryOp: Unknown operator."),
                };
                self.push(op);
                self.operand(e, exp, false)?;
            }
            E::LBINARY { exp1, operator, exp2 } => {
                let op = match operator {
                    DAE::Operator::AND { .. } => "and",
                    DAE::Operator::OR { .. } => "or",
                    _ => return error("ExpressionDumpTpl.dumpLogicalBinOp: Unknown operator."),
                };
                self.binary(exp, exp1, op, exp2)?;
            }
            E::LUNARY { operator, exp: e } => {
                if !matches!(operator, DAE::Operator::NOT { .. }) {
                    return error("ExpressionDumpTpl.dumpLogicalUnaryOp: Unknown operator.");
                }
                self.push("not ");
                self.operand(e, exp, false)?;
            }
            E::RELATION {
                exp1, operator, exp2, ..
            } => {
                let op = match operator {
                    DAE::Operator::LESS { .. } => "<",
                    DAE::Operator::LESSEQ { .. } => "<=",
                    DAE::Operator::GREATER { .. } => ">",
                    DAE::Operator::GREATEREQ { .. } => ">=",
                    DAE::Operator::EQUAL { .. } => "==",
                    DAE::Operator::NEQUAL { .. } => "<>",
                    DAE::Operator::USERDEFINED { .. } => "USERDEFINED",
                    _ => return error("ExpressionDumpTpl.dumpRelationOp: Unknown operator."),
                };
                self.binary(exp, exp1, op, exp2)?;
            }
            E::IFEXP {
                expCond,
                expThen,
                expElse,
            } => {
                self.push("if ");
                self.exp(expCond, delim)?;
                self.push(" then ");
                self.exp(expThen, delim)?;
                self.push(" else ");
                self.exp(expElse, delim)?;
            }
            E::CALL { path, expLst, attr } => {
                if attr.builtin && self.typeinfo {
                    self.push("/*");
                    self.unparse_type(&attr.ty)?;
                    self.push("*/ ");
                }
                self.call("", path, expLst, delim)?;
            }
            E::RECORD { path, exps, .. } => self.call("", path, exps, delim)?,
            E::PARTEVALFUNCTION { path, expList, .. } => self.call("function ", path, expList, delim)?,
            E::ARRAY { ty, scalar, array } => {
                if array.is_empty() && self.modelica_output {
                    self.push("fill(0,0)");
                } else {
                    if self.typeinfo {
                        if *scalar {
                            self.push("/* scalar ");
                            self.unparse_type(ty)?;
                            self.push("*/");
                        } else {
                            self.push("/* non-scalar ");
                            self.unparse_type(ty)?;
                            self.push(" */ ");
                        }
                    }
                    self.push("{");
                    self.exps(array, delim)?;
                    self.push("}");
                }
            }
            E::MATRIX { ty, matrix, .. } => {
                if self.typeinfo {
                    self.push("/* matrix ");
                    self.unparse_type(ty)?;
                    self.push(" */ ");
                }
                self.push("{{");
                self.list(matrix, "}, {", |d, row| d.exps(row, delim))?;
                self.push("}}");
            }
            E::RANGE { start, step, stop, .. } => {
                self.operand(start, exp, false)?;
                self.push(":");
                if let Some(step) = step {
                    self.operand(step, exp, false)?;
                    self.push(":");
                }
                self.operand(stop, exp, false)?;
            }
            E::TUPLE { PR } => {
                self.push("(");
                self.exps(PR, delim)?;
                self.push(")");
            }
            E::CAST { ty, exp: e } => {
                self.push("/*");
                self.ty(ty)?;
                self.push("*/(");
                self.exp(e, delim)?;
                self.push(")");
            }
            E::ASUB { exp: e, sub } => {
                self.sub_exp(e, delim)?;
                if self.typeinfo {
                    self.push("/*ASUB*/");
                }
                self.subscripts(sub)?;
            }
            E::TSUB { exp: e, ix, .. } => {
                self.sub_exp(e, delim)?;
                self.push("[");
                self.int(*ix);
                self.push("]");
            }
            E::LET { name, binding, body } => {
                self.push("let ");
                self.push(name);
                self.push(" = ");
                self.exp(binding, delim)?;
                self.push(" in ");
                self.exp(body, delim)?;
            }
            E::RSUB {
                exp: e, fieldName, ty, ..
            } => {
                if self.typeinfo {
                    self.push("/*RSUB: ");
                    self.unparse_type(ty)?;
                    self.push("*/");
                }
                self.sub_exp(e, delim)?;
                self.push(".");
                self.push(fieldName);
            }
            E::SIZE { exp: e, sz } => {
                self.push("size(");
                self.exp(e, delim)?;
                if let Some(dim) = sz {
                    self.push(", ");
                    self.exp(dim, delim)?;
                }
                self.push(")");
            }
            E::EMPTY { scope, name, tyStr, .. } => {
                self.push("<EMPTY(scope: ");
                self.push(scope);
                self.push(", name: ");
                self.cref(name)?;
                self.push(", ty: ");
                self.push(tyStr);
                self.push(")>");
            }
            E::REDUCTION {
                reductionInfo,
                expr,
                iterators,
            } => {
                self.path_no_qual(&reductionInfo.path);
                self.push("(");
                self.exp(expr, delim)?;
                self.push(" for ");
                if matches!(reductionInfo.iterType, Absyn::ReductionIterType::THREAD) {
                    self.push("threaded ");
                }
                self.list(iterators, ", ", |d, it| {
                    d.push(&it.id);
                    if let Some(guard) = &it.guardExp {
                        d.push(" guard ");
                        d.exp(guard, delim)?;
                    }
                    d.push(" in ");
                    d.exp(&it.exp, delim)
                })?;
                self.push(")");
            }
            E::METARECORDCALL { path, args, .. } => {
                self.path(path);
                self.push("(");
                self.exps(args, delim)?;
                self.push(")");
            }
            E::BOX { exp: e } => {
                self.push("#(");
                self.exp(e, delim)?;
                self.push(")");
            }
            E::UNBOX { exp: e, .. } => {
                self.push("unbox(");
                self.exp(e, delim)?;
                self.push(")");
            }
            E::SHARED_LITERAL { index, exp: e } => {
                if self.typeinfo {
                    self.push("/* Shared literal ");
                    self.int(*index);
                    self.push(" */ ");
                }
                self.exp(e, delim)?;
            }
        }
        Ok(())
    }

    fn binary(&mut self, exp: &Ref<DAE::Exp>, lhs: &Ref<DAE::Exp>, op: &str, rhs: &Ref<DAE::Exp>) -> Result<()> {
        self.operand(lhs, exp, true)?;
        self.push(" ");
        self.push(op);
        self.push(" ");
        self.operand(rhs, exp, false)
    }

    fn operand(&mut self, operand: &Ref<DAE::Exp>, operation: &Ref<DAE::Exp>, lhs: bool) -> Result<()> {
        if shouldParenthesize(operand, operation, lhs)? {
            self.push("(");
            self.exp(operand, QUOTE)?;
            self.push(")");
            Ok(())
        } else {
            self.exp(operand, QUOTE)
        }
    }

    fn sub_exp(&mut self, exp: &Ref<DAE::Exp>, delim: &str) -> Result<()> {
        use DAE::Exp as E;
        let paren = !matches!(
            &**exp,
            E::ICONST { .. }
                | E::RCONST { .. }
                | E::SCONST { .. }
                | E::BCONST { .. }
                | E::ENUM_LITERAL { .. }
                | E::CREF { .. }
                | E::CALL { .. }
                | E::ARRAY { .. }
                | E::MATRIX { .. }
                | E::TUPLE { .. }
                | E::CAST { .. }
                | E::SIZE { .. }
                | E::REDUCTION { .. }
        );
        if paren {
            self.push("(");
        }
        self.exp(exp, delim)?;
        if paren {
            self.push(")");
        }
        Ok(())
    }

    fn bin_op(&self, op: &DAE::Operator) -> Result<&'static str> {
        use DAE::Operator as O;
        let (plain, typed) = match op {
            O::ADD { .. } => ("+", "+"),
            O::SUB { .. } => ("-", "-"),
            O::MUL { .. } => ("*", "*"),
            O::DIV { .. } => ("/", "/"),
            O::POW { .. } => ("^", "^"),
            O::ADD_ARR { .. } => ("+", "+ /* ADD_ARR */"),
            O::SUB_ARR { .. } => ("-", "- /* SUB_ARR */"),
            O::MUL_ARR { .. } => (".*", ".* /* MUL_ARR */"),
            O::DIV_ARR { .. } => ("./", "./ /* DIV_ARR */"),
            O::POW_ARR { .. } => ("^", "^ /* POW_ARR */"),
            O::POW_ARR2 { .. } => (".^", ".^ /* POW_ARR2 */"),
            O::MUL_ARRAY_SCALAR { .. } => ("*", "* /* MUL_ARR_SCA */"),
            O::ADD_ARRAY_SCALAR { .. } => (".+", ".+ /* ADD_ARR_SCA */"),
            O::SUB_SCALAR_ARRAY { .. } => (".-", ".- /* SUB_SCA_ARR */"),
            O::POW_SCALAR_ARRAY { .. } => (".^", ".^ /* POW_SCA_ARR */"),
            O::POW_ARRAY_SCALAR { .. } => (".^", ".^ /* POW_ARR_SCA */"),
            O::MUL_SCALAR_PRODUCT { .. } => ("*", "* /* MUL_SCA_PRO */"),
            O::MUL_MATRIX_PRODUCT { .. } => ("*", "* /* MUL_MAT_PRO */"),
            O::DIV_SCALAR_ARRAY { .. } => ("./", "/ /* DIV_SCA_ARR */"),
            O::DIV_ARRAY_SCALAR { .. } => ("/", "/ /* DIV_ARR_SCA */"),
            _ => return error("ExpressionDumpTpl.dumpBinOp: Unknown operator."),
        };
        Ok(if self.typeinfo { typed } else { plain })
    }

    fn cref(&mut self, cref: &DAE::ComponentRef) -> Result<()> {
        use DAE::ComponentRef as C;
        match cref {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                self.push(ident);
                self.subscripts(subscriptLst)?;
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                self.push(ident);
                self.subscripts(subscriptLst)?;
                self.push(if self.modelica_output { "__" } else { "." });
                self.cref(componentRef)?;
            }
            C::WILD => self.push("_"),
            C::OPTIMICA_ATTR_INST_CREF { componentRef, instant } => {
                self.cref(componentRef)?;
                self.push("(");
                self.push(instant);
                self.push(")");
            }
        }
        Ok(())
    }

    fn subscripts(&mut self, subs: &metamodelica::List<Ref<DAE::Subscript>>) -> Result<()> {
        if subs.is_empty() {
            return Ok(());
        }
        if self.modelica_output {
            self.push("_");
            self.list(subs, "_", |d, s| d.subscript(s))
        } else {
            self.push("[");
            self.list(subs, ",", |d, s| d.subscript(s))?;
            self.push("]");
            Ok(())
        }
    }

    fn subscript(&mut self, sub: &DAE::Subscript) -> Result<()> {
        use DAE::Subscript as S;
        match sub {
            S::WHOLEDIM => {
                self.push(":");
                Ok(())
            }
            S::SLICE { exp } | S::INDEX { exp } | S::WHOLE_NONEXP { exp } => self.exp(exp, QUOTE),
        }
    }

    fn clock_kind(&mut self, clk: &DAE::ClockKind, delim: &str) -> Result<()> {
        use DAE::ClockKind as K;
        let (a, b) = match clk {
            K::INFERRED_CLOCK => {
                self.push("Clock()");
                return Ok(());
            }
            K::RATIONAL_CLOCK {
                intervalCounter,
                resolution,
            } => (intervalCounter, Some(resolution)),
            K::REAL_CLOCK { interval } => (interval, None),
            K::EVENT_CLOCK {
                condition,
                startInterval,
            } => (condition, Some(startInterval)),
            K::SOLVER_CLOCK { c, solverMethod } => (c, Some(solverMethod)),
        };
        self.push("Clock(");
        self.exp(a, delim)?;
        if let Some(b) = b {
            self.push(", ");
            self.exp(b, delim)?;
        }
        self.push(")");
        Ok(())
    }

    fn ty(&mut self, ty: &DAE::Type) -> Result<()> {
        use DAE::Type as T;
        match ty {
            T::T_INTEGER { .. } => self.push("Integer"),
            T::T_REAL { .. } => self.push("Real"),
            T::T_BOOL { .. } => self.push("Bool"),
            T::T_STRING { .. } => self.push("String"),
            T::T_ENUMERATION { path, .. } => self.path(path),
            T::T_ARRAY { ty, dims } => {
                self.ty(ty)?;
                self.push("[");
                self.list(dims, ", ", |d, dim| d.dimension(dim))?;
                self.push("]");
            }
            T::T_COMPLEX { complexClassType, .. } | T::T_SUBTYPE_BASIC { complexClassType, .. } => {
                self.path(&ClassInfUtil::getStateName(complexClassType))
            }
            T::T_FUNCTION {
                funcArg,
                funcResultType,
                ..
            } => {
                self.push("<function>(");
                self.list(funcArg, ", ", |d, arg| {
                    d.push(&arg.name);
                    Ok(())
                })?;
                self.push(") => ");
                self.ty(funcResultType)?;
            }
            T::T_FUNCTION_REFERENCE_VAR { functionType } | T::T_FUNCTION_REFERENCE_FUNC { functionType, .. } => {
                self.ty(functionType)?
            }
            T::T_TUPLE { types, .. } => {
                self.push("(");
                self.list(types, ", ", |d, t| d.ty(t))?;
            }
            T::T_CODE { .. } => self.push("#T_CODE#"),
            T::T_METABOXED { ty } => self.ty(ty)?,
            T::T_METAPOLYMORPHIC { name } => {
                self.push("polymorphic<");
                self.push(name);
                self.push(">");
            }
            T::T_UNKNOWN => self.push("#T_UNKNOWN#"),
            T::T_ANYTYPE { .. } => self.push("Any"),
            T::T_NORETCALL => self.push("#T_NORETCALL#"),
            _ => return Err("ExpressionDumpTpl.dumpType: no case matched"),
        }
        Ok(())
    }

    fn dimension(&mut self, dim: &DAE::Dimension) -> Result<()> {
        use DAE::Dimension as D;
        match dim {
            D::DIM_INTEGER { integer } => self.int(*integer),
            D::DIM_ENUM { enumTypeName, .. } => self.path(enumTypeName),
            D::DIM_EXP { exp } => self.exp(exp, QUOTE)?,
            D::DIM_UNKNOWN => self.push(":"),
            D::DIM_BOOLEAN => return Err("ExpressionDumpTpl.dumpDimension: no case matched"),
        }
        Ok(())
    }

    fn path(&mut self, path: &Absyn::Path) {
        match path {
            Absyn::Path::FULLYQUALIFIED { path } => {
                self.push(".");
                self.path(path);
            }
            Absyn::Path::QUALIFIED { name, path } => {
                self.push(name);
                self.push(if self.modelica_output { "__" } else { "." });
                self.path(path);
            }
            Absyn::Path::IDENT { name } => self.push(name),
        }
    }

    fn path_no_qual(&mut self, path: &Absyn::Path) {
        match path {
            Absyn::Path::FULLYQUALIFIED { path } => self.path(path),
            _ => self.path(path),
        }
    }
}
