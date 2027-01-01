/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC),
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

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#include "StringHandlerTest.h"
#include "Util.h"
#include "MainWindow.h"

OMEDITTEST_MAIN(StringHandlerTest)

void StringHandlerTest::makeVariablePartsWithIndTest()
{
  QFETCH(QString, string);
  QFETCH(QStringList, result);

  QCOMPARE(StringHandler::makeVariablePartsWithInd(string), result);
}

void StringHandlerTest::makeVariablePartsWithIndTest_data()
{
  QTest::addColumn<QString>("string");
  QTest::addColumn<QStringList>("result");

  QTest::newRow("Simple")
    << "foo"
    << QStringList({"foo"});

  QTest::newRow("Qualified")
    << "emf.flange.phi"
    << QStringList({"emf", "flange", "phi"});

  QTest::newRow("Quoted1")
    << "'sub.y'"
    << QStringList({"'sub.y'"});

  QTest::newRow("Quoted2")
    << "sub.'y'"
    << QStringList({"sub", "'y'"});

  QTest::newRow("Array1D")
    << "paramTable[1]"
    << QStringList({"paramTable", "[1]"});

  QTest::newRow("Array2D")
    << "paramTable[1,1]"
    << QStringList({"paramTable", "[1,1]"});
}

void StringHandlerTest::removeTypePrefix()
{
  QFETCH(QString, string);
  QFETCH(QString, typeName);
  QFETCH(QString, result);

  StringHandler::removeTypePrefix(string, typeName);
  QCOMPARE(string, result);
}

void StringHandlerTest::removeTypePrefix_data()
{
  QTest::addColumn<QString>("string");
  QTest::addColumn<QString>("typeName");
  QTest::addColumn<QString>("result");

  QTest::newRow("removeTypePrefix 1")
      << "P.Dynamics.FixedInitial"
      << "P.Dynamics"
      << "FixedInitial";

  QTest::newRow("removeTypePrefix 2")
      << "Modelica.Blocks.Types.Enumeration.Periodic"
      << "Modelica.Blocks.Types.Enumeration"
      << "Periodic";
}

void StringHandlerTest::pathFunctions()
{
  QFETCH(QString, path);
  QFETCH(QString, result_getLastWordAfterDot);
  QFETCH(QString, result_removeLastWordAfterDot);
  QFETCH(QString, result_getFirstWordBeforeDot);
  QFETCH(QString, result_removeFirstWordBeforeDot);
  QFETCH(QStringList, result_splitPath);

  QCOMPARE(StringHandler::getLastWordAfterDot(path), result_getLastWordAfterDot);
  QCOMPARE(StringHandler::removeLastWordAfterDot(path), result_removeLastWordAfterDot);
  QCOMPARE(StringHandler::getFirstWordBeforeDot(path), result_getFirstWordBeforeDot);
  QCOMPARE(StringHandler::removeFirstWordBeforeDot(path), result_removeFirstWordBeforeDot);
  QCOMPARE(StringHandler::splitPath(path), result_splitPath);
}

void StringHandlerTest::pathFunctions_data()
{
  QTest::addColumn<QString>("path");
  QTest::addColumn<QString>("result_getLastWordAfterDot");
  QTest::addColumn<QString>("result_removeLastWordAfterDot");
  QTest::addColumn<QString>("result_getFirstWordBeforeDot");
  QTest::addColumn<QString>("result_removeFirstWordBeforeDot");
  QTest::addColumn<QStringList>("result_splitPath");

  QTest::newRow("Empty path")
    << ""
    << ""
    << ""
    << ""
    << ""
    << QStringList({});

  QTest::newRow("Path 1")
    << "A.B"
    << QString("B")
    << QString("A")
    << QString("A")
    << QString("B")
    << QStringList({"A", "B"});

  QTest::newRow("Path 2")
    << "A.B.'C'"
    << QString("'C'")
    << QString("A.B")
    << QString("A")
    << QString("B.'C'")
    << QStringList({"A", "B", "'C'"});

  QTest::newRow("Path 3")
    << "A.B.'C.D'"
    << QString("'C.D'")
    << QString("A.B")
    << QString("A")
    << QString("B.'C.D'")
    << QStringList({"A", "B", "'C.D'"});

  QTest::newRow("Path 4")
    << "A.B.'C.D'.E"
    << QString("E")
    << QString("A.B.'C.D'")
    << QString("A")
    << QString("B.'C.D'.E")
    << QStringList({"A", "B", "'C.D'", "E"});

  QTest::newRow("Path 5")
    << "'BM_Idempotent_lowered'"
    << QString("'BM_Idempotent_lowered'")
    << QString("'BM_Idempotent_lowered'")
    << QString("'BM_Idempotent_lowered'")
    << QString("'BM_Idempotent_lowered'")
    << QStringList({"'BM_Idempotent_lowered'"});

  QTest::newRow("Path 6")
    << "'BM_Idempotent_lowered'.'BM_Idempotent'"
    << QString("'BM_Idempotent'")
    << QString("'BM_Idempotent_lowered'")
    << QString("'BM_Idempotent_lowered'")
    << QString("'BM_Idempotent'")
    << QStringList({"'BM_Idempotent_lowered'", "'BM_Idempotent'"});
}

void StringHandlerTest::decodeCIdentifier()
{
  QCOMPARE(StringHandler::decodeCIdentifier("Q_f"), QString("Q_f"));
  QCOMPARE(StringHandler::decodeCIdentifier("Q__omcQ_27f_2B_C3_A4_27"), QString::fromUtf8("Q_'f+\xC3\xA4'"));
  QCOMPARE(StringHandler::decodeCIdentifier("_omcQ_27a_20b_27_g__omcQ_271_27"), QString("'a b'_g_'1'"));
  QCOMPARE(StringHandler::decodeCIdentifier("_omcQ_27_5C_27_27"), QString("'\\''"));
  QCOMPARE(StringHandler::decodeCIdentifier("_omcQ_24tmpVar1"), QString("_omcQ_24tmpVar1"));
}

void StringHandlerTest::errorKind()
{
  QCOMPARE(StringHandler::getErrorKind(".OpenModelica.Scripting.ErrorKind.syntax"), StringHandler::Syntax);
  QCOMPARE(StringHandler::getErrorKind("OpenModelica.Scripting.ErrorKind.syntax"), StringHandler::Syntax);
  QCOMPARE(StringHandler::getErrorKind("OpenModelica.Scripting.ErrorKind.unknown"), StringHandler::NoOMErrorKind);
}

void StringHandlerTest::errorType()
{
  QCOMPARE(StringHandler::getErrorType(".OpenModelica.Scripting.ErrorLevel.internal"), StringHandler::Internal);
  QCOMPARE(StringHandler::getErrorType("OpenModelica.Scripting.ErrorLevel.internal"), StringHandler::Internal);
  QCOMPARE(StringHandler::getErrorType(".OpenModelica.Scripting.ErrorLevel.notification"), StringHandler::Notification);
  QCOMPARE(StringHandler::getErrorType("OpenModelica.Scripting.ErrorLevel.notification"), StringHandler::Notification);
  QCOMPARE(StringHandler::getErrorType(".OpenModelica.Scripting.ErrorLevel.warning"), StringHandler::Warning);
  QCOMPARE(StringHandler::getErrorType("OpenModelica.Scripting.ErrorLevel.warning"), StringHandler::Warning);
  QCOMPARE(StringHandler::getErrorType(".OpenModelica.Scripting.ErrorLevel.error"), StringHandler::OMError);
  QCOMPARE(StringHandler::getErrorType("OpenModelica.Scripting.ErrorLevel.error"), StringHandler::OMError);
  QCOMPARE(StringHandler::getErrorType("OpenModelica.Scripting.ErrorLevel.unknown"), StringHandler::NoOMError);
}

void StringHandlerTest::cleanupTestCase()
{
  MainWindow::instance()->close();
}
