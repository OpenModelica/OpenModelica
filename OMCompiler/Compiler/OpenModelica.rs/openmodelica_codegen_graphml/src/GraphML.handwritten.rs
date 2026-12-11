// mmtorust-replaces: dumpGraph

use super::*;
use openmodelica_tpl::Tpl;

pub fn dumpGraph(iGraphInfo: GraphInfo, iFileName: ArcStr) -> Result<()> {
    let mut attributes: Vec<&Attribute> = iGraphInfo.attributes.iter().collect();
    attributes.reverse();
    let d = Dump {
        graphs: iGraphInfo.graphs.iter().collect(),
        nodes: iGraphInfo.nodes.iter().collect(),
        attributes,
        node_key: &iGraphInfo.graphNodeKey,
        edge_key: &iGraphInfo.graphEdgeKey,
    };
    let mut w = W {
        out: String::new(),
        ind: 0,
        start: true,
    };
    w.line(r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#);
    w.line(concat!(
        r#"<graphml xmlns="http://graphml.graphdrawing.org/xmlns" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
        r#" xmlns:y="http://www.yworks.com/xml/graphml" xmlns:yed="http://www.yworks.com/xml/yed/3""#,
        r#" xsi:schemaLocation="http://graphml.graphdrawing.org/xmlns http://www.yworks.com/xml/schema/graphml/1.1/ygraphml.xsd">"#
    ));
    w.blank();
    w.indent(4, |w| {
        w.text(r#"<key for="node" id=""#);
        w.s(d.node_key);
        w.line(r#"" yfiles.type="nodegraphics"/>"#);
        w.line(r#"<key attr.name="description" attr.type="string" for="node" id="ddesc" />"#);
        w.text(r#"<key for="edge" id=""#);
        w.s(d.edge_key);
        w.line(r#"" yfiles.type="edgegraphics"/>"#);
        w.blank();
        w.lines(d.attributes.iter(), |w, a| w.att_def(a))?;
        w.soft_nl();
        w.blank();
        w.text("<!-- Graph Idx: ");
        w.int(d.graphs.len() as i64);
        w.line(" -->");
        let top = d.graphs.last().ok_or("GraphML.dumpGraph: no graph")?;
        d.graph(w, top, Some(&iGraphInfo.edges))?;
        w.soft_nl();
        Ok(())
    })?;
    w.text("</graphml>");
    Tpl::textFile(Tpl::stringText(w.out.into()), iFileName)
}

struct Dump<'a> {
    graphs: Vec<&'a Graph>,
    nodes: Vec<&'a Node>,
    /// In the order they were added: attribute i is `attributes[i - 1]`.
    attributes: Vec<&'a Attribute>,
    node_key: &'a str,
    edge_key: &'a str,
}

/// Graphs and nodes are prepended when added: index i is the i-th from the end.
fn nth_back<'a, T>(v: &[&'a T], i: i32) -> Result<&'a T> {
    match usize::try_from(i) {
        Ok(i) if (1..=v.len()).contains(&i) => Ok(v[v.len() - i]),
        _ => Err("GraphML.dumpGraph: index out of range"),
    }
}

impl Dump<'_> {
    fn graph(&self, w: &mut W, g: &Graph, edges: Option<&metamodelica::List<Edge>>) -> Result<()> {
        w.text(r#"<graph edgedefault=""#);
        w.text(if g.directed { "directed" } else { "undirected" });
        w.text(r#"" id=""#);
        w.s(&g.id);
        w.line(r#"">"#);
        w.indent(4, |w| {
            w.lines(g.attValues.iter(), |w, v| self.att_key(w, v))?;
            w.soft_nl();
            w.lines(g.nodeIdc.iter(), |w, &i| self.node(w, nth_back(&self.nodes, i)?))?;
            w.soft_nl();
            w.nl();
            if let Some(edges) = edges {
                w.lines(edges.iter(), |w, e| self.edge(w, e))?;
            }
            w.soft_nl();
            Ok(())
        })?;
        w.text("</graph>");
        Ok(())
    }

    fn node(&self, w: &mut W, node: &Node) -> Result<()> {
        match node {
            Node::NODE {
                id,
                color,
                border,
                nodeLabels,
                shapeType,
                optDesc,
                attValues,
            } => {
                w.text(r#"<node id=""#);
                w.s(id);
                w.line(r#"">"#);
                w.indent(4, |w| {
                    w.lines(attValues.iter(), |w, v| self.att_key(w, v))?;
                    w.soft_nl();
                    w.text(r#"<data key="ddesc"><![CDATA["#);
                    if let Some(desc) = optDesc {
                        w.s(desc);
                    }
                    w.line("]]></data>");
                    w.text(r#"<data key=""#);
                    w.s(self.node_key);
                    w.line(r#"">"#);
                    w.line("    <y:ShapeNode>");
                    w.indent(6, |w| {
                        w.text(r##"<y:Fill color="#"##);
                        w.s(color);
                        w.line(r#"" transparent="false"/>"#);
                        w.text(r##"<y:BorderStyle color="#000000" type="line" width=""##);
                        w.text(&realString(*border));
                        w.line(r#""/>"#);
                        w.lines(nodeLabels.iter(), |w, l| {
                            w.node_label(l);
                            Ok(())
                        })?;
                        w.soft_nl();
                        w.text(r#"<y:Shape type=""#);
                        w.text(shape_type(shapeType));
                        w.line(r#""/>"#);
                        Ok(())
                    })?;
                    w.line("    </y:ShapeNode>");
                    w.line("</data>");
                    Ok(())
                })?;
            }
            Node::GROUPNODE {
                id,
                internalGraphIdx,
                isFolded,
                header,
            } => {
                w.text(r#"<node id=""#);
                w.s(id);
                w.text(r#"" yfiles.foldertype=""#);
                w.text(if *isFolded { "folder" } else { "group" });
                w.line(r#"">"#);
                w.indent(2, |w| {
                    w.text(r#"<data key=""#);
                    w.s(self.node_key);
                    w.line(r#"">"#);
                    w.line("  <y:ProxyAutoBoundsNode>");
                    w.indent(4, |w| {
                        w.text(r#"<y:Realizers active=""#);
                        w.text(if *isFolded { "1" } else { "0" });
                        w.line(r#"">"#);
                        w.line("  <y:GroupNode>");
                        w.line(r##"    <y:Fill color="#F5F5F5" transparent="false"/>"##);
                        w.indent(4, |w| {
                            w.text(concat!(
                                r##"<y:NodeLabel alignment="right" autoSizePolicy="node_width" backgroundColor="#EBEBEB""##,
                                r#" borderDistance="0.0" fontFamily="Dialog" fontSize="15" fontStyle="plain""#,
                                r##" hasLineColor="false" modelName="internal" modelPosition="t" textColor="#000000" visible="true">"##
                            ));
                            w.s(header);
                            w.line("</y:NodeLabel>");
                            w.line(r#"<y:Shape type="roundrectangle"/>"#);
                            w.line(r#"<y:State closed="false" closedHeight="50.0" closedWidth="50.0" innerGraphDisplayEnabled="false"/>"#);
                            w.line(r#"<y:Insets bottom="15" bottomF="15.0" left="15" leftF="15.0" right="15" rightF="15.0" top="15" topF="15.0"/>"#);
                            w.line(r#"<y:BorderInsets bottom="0" bottomF="0.0" left="0" leftF="0.0" right="0" rightF="0.0" top="0" topF="0.0"/>"#);
                            Ok(())
                        })?;
                        w.line("  </y:GroupNode>");
                        w.line("  <y:GroupNode>");
                        w.line(r#"    <y:Geometry height="50.0" width="50.0" x="0.0" y="60.0"/>"#);
                        w.line(r##"    <y:Fill color="#F5F5F5" transparent="false"/>"##);
                        w.line(r##"    <y:BorderStyle color="#000000" type="dashed" width="1.0"/>"##);
                        w.indent(4, |w| {
                            w.text(concat!(
                                r##"<y:NodeLabel alignment="right" autoSizePolicy="node_width" backgroundColor="#EBEBEB""##,
                                r#" borderDistance="0.0" fontFamily="Dialog" fontSize="15" fontStyle="plain""#,
                                r#" hasLineColor="false" height="22.37646484375" modelName="internal" modelPosition="t""#,
                                r##" textColor="#000000" visible="true">"##
                            ));
                            w.s(header);
                            w.line("</y:NodeLabel>");
                            w.line(r#"<y:Shape type="roundrectangle"/>"#);
                            w.line(r#"<y:State closed="true" closedHeight="50.0" closedWidth="50.0" innerGraphDisplayEnabled="false"/>"#);
                            w.line(r#"<y:Insets bottom="5" bottomF="5.0" left="5" leftF="5.0" right="5" rightF="5.0" top="5" topF="5.0"/>"#);
                            w.line(r#"<y:BorderInsets bottom="0" bottomF="0.0" left="0" leftF="0.0" right="0" rightF="0.0" top="0" topF="0.0"/>"#);
                            Ok(())
                        })?;
                        w.line("  </y:GroupNode>");
                        w.line("</y:Realizers>");
                        Ok(())
                    })?;
                    w.line("  </y:ProxyAutoBoundsNode>");
                    w.line("</data>");
                    let graph = nth_back(&self.graphs, *internalGraphIdx)?;
                    w.text("<!-- Graph Idx: ");
                    w.int((self.graphs.len() + 1) as i64 - *internalGraphIdx as i64);
                    w.line(" -->");
                    self.graph(w, graph, None)?;
                    w.soft_nl();
                    Ok(())
                })?;
            }
        }
        w.text("</node>");
        Ok(())
    }

    fn edge(&self, w: &mut W, e: &Edge) -> Result<()> {
        w.text(r#"<edge id=""#);
        w.s(&e.id);
        w.text(r#"" source=""#);
        w.s(&e.source);
        w.text(r#"" target=""#);
        w.s(&e.target);
        w.line(r#"">"#);
        w.indent(2, |w| {
            w.lines(e.attValues.iter(), |w, v| self.att_key(w, v))?;
            w.soft_nl();
            w.text(r#"<data key=""#);
            w.s(self.edge_key);
            w.line(r#"">"#);
            w.line("  <y:PolyLineEdge>");
            w.line(r#"    <y:Path sx="0.0" sy="0.0" tx="0.0" ty="0.0"/>"#);
            w.indent(4, |w| {
                w.text(r##"<y:LineStyle color="#"##);
                w.s(&e.color);
                w.text(r#"" type=""#);
                w.text(match e.lineType {
                    LineType::LINE => "line",
                    LineType::DASHED => "dashed",
                    LineType::DASHEDDOTTED => "dasheddotted",
                });
                w.text(r#"" width=""#);
                w.text(&realString(e.lineWidth));
                w.line(r#""/>"#);
                w.text(r#"<y:Arrows source=""#);
                w.text(arrow_type(&e.arrows.0));
                w.text(r#"" target=""#);
                w.text(arrow_type(&e.arrows.1));
                w.line(r#""/>"#);
                w.text(r#"<y:BendStyle smoothed=""#);
                w.text(if e.smooth { "true" } else { "false" });
                w.line(r#""/>"#);
                w.lines(e.edgeLabels.iter(), |w, l| {
                    w.edge_label(l);
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            w.line("  </y:PolyLineEdge>");
            w.line("</data>");
            Ok(())
        })?;
        w.text("</edge>");
        Ok(())
    }

    fn att_key(&self, w: &mut W, (idx, val): &(i32, ArcStr)) -> Result<()> {
        let att = usize::try_from(*idx)
            .ok()
            .and_then(|i| self.attributes.get(i.wrapping_sub(1)))
            .ok_or("GraphML.dumpGraph: unknown attribute")?;
        w.text(r#"<data key="cust"#);
        w.int(*idx as i64);
        if matches!(att.attType, AttributeType::TYPE_STRING) {
            w.text(r#""><![CDATA["#);
            w.s(val);
            w.text("]]></data>");
        } else {
            w.text(r#"">"#);
            w.s(val);
            w.text("</data>");
        }
        Ok(())
    }
}

fn shape_type(shape: &ShapeType) -> &'static str {
    match shape {
        ShapeType::RECTANGLE => "rectangle",
        ShapeType::ROUNDRECTANGLE => "roundrectangle",
        ShapeType::ELLIPSE => "ellipse",
        ShapeType::PARALLELOGRAM => "parallelogram",
        ShapeType::HEXAGON => "hexagon",
        ShapeType::TRIANGLE => "triangle",
        ShapeType::OCTAGON => "octagon",
        ShapeType::DIAMOND => "diamond",
        ShapeType::TRAPEZOID => "trapezoid",
        ShapeType::TRAPEZOID2 => "trapezoid2",
    }
}

fn arrow_type(arrow: &ArrowType) -> &'static str {
    match arrow {
        ArrowType::ARROWSTANDART => "standard",
        ArrowType::ARROWNONE => "none",
        ArrowType::ARROWCONCAVE => "concave",
    }
}

fn font_style(style: &FontStyle) -> &'static str {
    match style {
        FontStyle::FONTPLAIN => "plain",
        FontStyle::FONTBOLD => "bold",
        FontStyle::FONTITALIC => "italic",
        FontStyle::FONTBOLDITALIC => "bolditalic",
    }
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

    /// Items separated by new-lines.
    fn lines<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                self.nl();
            }
            f(self, item)?;
        }
        Ok(())
    }

    fn att_def(&mut self, a: &Attribute) -> Result<()> {
        self.text(r#"<key attr.name=""#);
        self.s(&a.name);
        self.text(r#"" attr.type=""#);
        self.text(match a.attType {
            AttributeType::TYPE_STRING => "string",
            AttributeType::TYPE_BOOLEAN => "boolean",
            AttributeType::TYPE_INTEGER => "int",
            AttributeType::TYPE_DOUBLE => "double",
        });
        self.text(r#"" for=""#);
        self.text(match a.attTarget {
            AttributeTarget::TARGET_NODE => "node",
            AttributeTarget::TARGET_EDGE => "edge",
            AttributeTarget::TARGET_GRAPH => "graph",
        });
        self.text(r#"" id="cust"#);
        self.int(a.attIdx as i64);
        self.line(r#"">"#);
        self.indent(4, |w| {
            w.text("<default>");
            w.s(&a.defaultValue);
            w.line("</default>");
            Ok(())
        })?;
        self.text("</key>");
        Ok(())
    }

    fn background_color(&mut self, color: &Option<ArcStr>) {
        if let Some(color) = color {
            self.text(r##"backgroundColor="#"##);
            self.s(color);
            self.text(r#"""#);
        }
    }

    fn node_label(&mut self, label: &NodeLabel) {
        let (text, background, style, position) = match label {
            NodeLabel::NODELABEL_INTERNAL {
                text,
                backgroundColor,
                fontStyle,
            } => (text, backgroundColor, fontStyle, None),
            NodeLabel::NODELABEL_CORNER {
                text,
                backgroundColor,
                fontStyle,
                position,
            } => (text, backgroundColor, fontStyle, Some(position)),
        };
        self.text(r#"<y:NodeLabel alignment="center" autoSizePolicy="content" "#);
        self.background_color(background);
        self.text(r#" fontFamily="Dialog" fontSize="12" fontStyle=""#);
        self.text(font_style(style));
        match position {
            None => self.text(r#"" hasLineColor="false" modelName="internal" modelPosition="c""#),
            Some(position) => {
                self.text(r#"" hasLineColor="false" modelName="corners" modelPosition=""#);
                self.s(position);
                self.text(r#"""#);
            }
        }
        self.text(r##" textColor="#000000" visible="true">"##);
        self.s(text);
        self.text("</y:NodeLabel>");
    }

    fn edge_label(&mut self, label: &EdgeLabel) {
        self.text(r#"<y:EdgeLabel alignment="center" distance="2.0" fontFamily="Dialog" "#);
        self.background_color(&label.backgroundColor);
        self.text(r#" fontSize=""#);
        self.int(label.fontSize as i64);
        self.text(concat!(
            r#"" fontStyle="plain" hasBackgroundColor="false" hasLineColor="false" modelName="side_slider""#,
            r#" preferredPlacement="anywhere" visible="true">"#
        ));
        self.s(&label.text);
        self.text("</y:EdgeLabel>");
    }
}
