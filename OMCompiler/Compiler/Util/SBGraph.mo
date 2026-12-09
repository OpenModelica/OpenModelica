/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

encapsulated package SBGraph<VertexT, EdgeT>
  import Vector;

protected
  import List;
  import StringUtil;

public
  partial function VertexEq
    input VertexT v1;
    input VertexT v2;
    output Boolean equal;
  end VertexEq;

  partial function EdgeEq
    input EdgeT e1;
    input EdgeT e2;
    output Boolean equal;
  end EdgeEq;

  partial function VertexStr
    input VertexT v;
    output String str;
  end VertexStr;

  partial function EdgeStr
    input EdgeT e;
    output String str;
  end EdgeStr;

  type VertexDescriptor = Integer;

  // types of sets
  // V - generic vertex set (F u U)
  // F - function/equation vertex set
  // U - unknown/variable vertex set
  // E - edge set
  type SetType = enumeration(V, F, U, E);

  function edge_finder
    input Integer index;
    input EdgeT e;
    input Vector<EdgeT> edges;
    input EdgeEq eqFn;
    output Boolean matching = eqFn(e, Vector.get(edges, index));
  end edge_finder;

  uniontype IncidenceList<VertexT, EdgeT>

  public
    record INCIDENCE_LIST
      Vector<VertexT> vertices;
      Vector<EdgeT> edges;
      Vector<list<Integer>> graph;
      VertexEq vertEqFn;
      EdgeEq edgeEqFn;
      VertexStr vertToString;
      EdgeStr edgeToString;
    end INCIDENCE_LIST;

    function new
      input VertexEq vertexEq;
      input EdgeEq edgeEq;
      input VertexStr vertexStr;
      input EdgeStr edgeStr;
      output IncidenceList<VertexT, EdgeT> il;
    protected
      type Indices = list<Integer>;
    algorithm
      il := INCIDENCE_LIST(Vector.new<VertexT>(), Vector.new<EdgeT>(), Vector.new<Indices>(), vertexEq, edgeEq, vertexStr, edgeStr);
    end new;

    function getRow
      input IncidenceList<VertexT, EdgeT> il;
      input VertexDescriptor d;
      output list<Integer> row;
    algorithm
      row := Vector.get(il.graph, d);
    end getRow;

    function addVertex
      input IncidenceList<VertexT, EdgeT> il;
      input VertexT v;
      output VertexDescriptor d;
    algorithm
      Vector.push(il.vertices, v);
      Vector.push(il.graph, {});
      d := Vector.size(il.vertices);
    end addVertex;

    function getVertex
      input IncidenceList<VertexT, EdgeT> il;
      input VertexDescriptor d;
      output VertexT v;
    algorithm
      v := Vector.get(il.vertices, d);
    end getVertex;

    function addEdge
      input IncidenceList<VertexT, EdgeT> il;
      input VertexDescriptor d1;
      input VertexDescriptor d2;
      input EdgeT e;
      output Integer ei;
    protected
      list<Integer> eil;
    algorithm
      eil := Vector.get(il.graph, d1);

      ei := List.positionOnTrue(eil,
        function edge_finder(e = e, edges = il.edges, eqFn = il.edgeEqFn));

      if ei == -1 then
        Vector.push(il.edges, e);
        ei := Vector.size(il.edges);
        Vector.update(il.graph, d1, ei :: eil);
        Vector.update(il.graph, d2, ei :: Vector.get(il.graph, d2));
      else
        Vector.update(il.edges, ei, e);
      end if;
    end addEdge;

    function getEdge
      input IncidenceList<VertexT, EdgeT> il;
      input Integer d;
      output EdgeT e;
    algorithm
      e := Vector.get(il.edges, d);
    end getEdge;

    function vertexCount
      input IncidenceList<VertexT, EdgeT> il;
      output Integer count = Vector.size(il.vertices);
    end vertexCount;

    function edgeCount
      input IncidenceList<VertexT, EdgeT> il;
      output Integer count = Vector.size(il.edges);
    end edgeCount;

    function toString
      input IncidenceList<VertexT, EdgeT> il;
      output String str;
    protected
      // somehow this is needed and can't be applied directly
      VertexStr vertToString = il.vertToString;
      EdgeStr edgeToString = il.edgeToString;
    algorithm
      str := StringUtil.headline_2("Set-Based Graph") + "\n";
      str := str + stringDelimitList(list(vertToString(v) for v in Vector.toList(il.vertices)), "\n") + "\n";
      str := str + stringDelimitList(list(edgeToString(e) for e in Vector.toList(il.edges)), "\n") + "\n";
    end toString;

  end IncidenceList;

  annotation(__OpenModelica_Interface="util");
end SBGraph;