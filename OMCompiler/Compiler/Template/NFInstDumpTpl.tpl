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

package NFInstDumpTpl

import interface NFInstDumpTV;
import AbsynDumpTpl;
import ExpressionDumpTpl;

template dumpExp(DAE.Exp exp)
::= ExpressionDumpTpl.dumpExp(exp, "\"")
end dumpExp;

//template dumpConnections(Connections conn)
//::=
//match conn
//  case CONNECTIONS(__) then
//    let conn_str = (connections |> c => dumpConnection(c) ;separator="\n")
//    '<%conn_str%>'
//end dumpConnections;
//
//template dumpConnection(Connection connection)
//::=
//match connection
//  case CONNECTION(__) then
//    let lhs_str = dumpConnector(lhs)
//    let rhs_str = dumpConnector(rhs)
//    'connect(<%lhs_str%>, <%rhs_str%>)'
//end dumpConnection;
//
//template dumpConnector(Connector connector)
//::=
//match connector
//  case CONNECTOR(__) then
//    let name_str = ExpressionDumpTpl.dumpCref(name)
//    let face_str = dumpFace(face)
//    '<%name_str%> <<%face_str%>>'
//end dumpConnector;
//
//template dumpFace(Face face)
//::=
//match face
//  case INSIDE() then 'inside'
//  case OUTSIDE() then 'outside'
//  case NO_FACE() then 'no_face'
//end dumpFace;

template dumpDimension(NFInstTypes.Dimension dim)
::=
match dim
  case UNTYPED_DIMENSION(__) then ExpressionDumpTpl.dumpDimension(dimension)
  case TYPED_DIMENSION(__) then ExpressionDumpTpl.dumpDimension(dimension)
end dumpDimension;

annotation(__OpenModelica_Interface="frontend");
end NFInstDumpTpl;
// vim: filetype=susan sw=2 sts=2
