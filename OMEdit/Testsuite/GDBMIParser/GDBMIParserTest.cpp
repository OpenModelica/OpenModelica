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

#include "GDBMIParser.h"

#include <QtTest>

using namespace GDBMIParser;

namespace {

std::string valueString(const GDBMIValue *pValue);

std::string resultsString(const GDBMIResultList &results)
{
  std::string str;
  for (const GDBMIResult *pResult : results) {
    str += (str.empty() ? "" : ",") + pResult->variable + "=" + valueString(pResult->miValue);
  }
  return str;
}

std::string valueString(const GDBMIValue *pValue)
{
  switch (pValue->type) {
    case GDBMIValue::ConstantValue:
      return pValue->value;
    case GDBMIValue::TupleValue:
      return "{" + resultsString(pValue->miTuple->miResultsList) + "}";
    case GDBMIValue::ListValue: {
      std::string str;
      for (const GDBMIValue *pElement : pValue->miList->miValuesList) {
        str += (str.empty() ? "" : ",") + valueString(pElement);
      }
      return "[" + str + resultsString(pValue->miList->miResultsList) + "]";
    }
    default:
      return "?";
  }
}

std::string recordString(const GDBMIResultRecord *pRecord)
{
  std::string results = resultsString(pRecord->miResultsList);
  return std::to_string(pRecord->token) + " " + pRecord->cls + (results.empty() ? "" : "," + results);
}

/* Async records print as "A token class,results", result records as "R token class,results". */
QString responseString(const GDBMIResponse *pResponse)
{
  std::string str;
  for (const GDBMIOutOfBandRecord *pRecord : pResponse->miOutOfBandRecordList) {
    if (pRecord->type == GDBMIOutOfBandRecord::AsyncRecord) {
      str += "A " + recordString(pRecord->miResultRecord) + "\n";
    } else {
      str += "~@&"[pRecord->miStreamRecord->type] + pRecord->miStreamRecord->value + "\n";
    }
  }
  if (pResponse->miResultRecord) {
    str += "R " + recordString(pResponse->miResultRecord) + "\n";
  }
  return QString::fromStdString(str);
}

} // namespace

class GDBMIParserTest : public QObject
{
  Q_OBJECT

private slots:
  void parse_data();
  void parse();
  void listTypes();
  void parseError_data();
  void parseError();
};

void GDBMIParserTest::parse_data()
{
  QTest::addColumn<QString>("output");
  QTest::addColumn<int>("type");
  QTest::addColumn<QString>("expected");

  QTest::newRow("result record")
    << "6^done,bkpt={number=\"1\",type=\"breakpoint\",thread-groups=[\"i1\"],original-location=\"fact\"}"
    << int(GDBMIResponse::ResultRecordResponse)
    << "R 6 done,bkpt={number=\"1\",type=\"breakpoint\",thread-groups=[\"i1\"],original-location=\"fact\"}\n";
  QTest::newRow("result record without token")
    << "^running"
    << int(GDBMIResponse::ResultRecordResponse)
    << "R -1 running\n";
  QTest::newRow("stack")
    << "14^done,stack=[frame={level=\"0\",func=\"fact\",args=[{name=\"n\",value=\"5\"}]},frame={level=\"1\",func=\"main\"}]"
    << int(GDBMIResponse::ResultRecordResponse)
    << "R 14 done,stack=[frame={level=\"0\",func=\"fact\",args=[{name=\"n\",value=\"5\"}]},frame={level=\"1\",func=\"main\"}]\n";
  QTest::newRow("error")
    << "21^error,msg=\"No symbol \\\"x\\\" in current context.\""
    << int(GDBMIResponse::ResultRecordResponse)
    << "R 21 error,msg=\"No symbol \\\"x\\\" in current context.\"\n";
  QTest::newRow("escaped backslash before closing quote")
    << "18^done,value=\"c:\\\\dir\\\\\",next=\"1\""
    << int(GDBMIResponse::ResultRecordResponse)
    << "R 18 done,value=\"c:\\\\dir\\\\\",next=\"1\"\n";
  QTest::newRow("empty tuple and list")
    << "7^done,a={},b=[],c=[[],{}]"
    << int(GDBMIResponse::ResultRecordResponse)
    << "R 7 done,a={},b=[],c=[[],{}]\n";
  QTest::newRow("exec async")
    << "*stopped,reason=\"exited\",exit-code=\"01\""
    << int(GDBMIResponse::OutOfBandRecordResponse)
    << "A -1 stopped,reason=\"exited\",exit-code=\"01\"\n";
  QTest::newRow("async token is ignored")
    << "5*running,thread-id=\"all\""
    << int(GDBMIResponse::OutOfBandRecordResponse)
    << "A -1 running,thread-id=\"all\"\n";
  QTest::newRow("notify async with any class")
    << "=breakpoint-modified,bkpt={number=\"1\"}"
    << int(GDBMIResponse::OutOfBandRecordResponse)
    << "A -1 breakpoint-modified,bkpt={number=\"1\"}\n";
  QTest::newRow("streams")
    << "~\"Reading symbols\\n\"@\"target\"&\"log \\\"x\\\"\""
    << int(GDBMIResponse::OutOfBandRecordResponse)
    << "~\"Reading symbols\\n\"\n@\"target\"\n&\"log \\\"x\\\"\"\n";
  QTest::newRow("records and result record")
    << "=thread-created,id=\"1\"\n*running\n3^done   \r\n"
    << int(GDBMIResponse::ResultRecordResponse)
    << "A -1 thread-created,id=\"1\"\nA -1 running\nR 3 done\n";
  QTest::newRow("program output")
    << "hello = world!"
    << int(GDBMIResponse::NoneResponse)
    << "";
  QTest::newRow("program output with a number")
    << "120 a b"
    << int(GDBMIResponse::NoneResponse)
    << "";
}

void GDBMIParserTest::parse()
{
  QFETCH(QString, output);
  QFETCH(int, type);
  QFETCH(QString, expected);

  GDBMIResponse *pResponse = parseGDBOutput(output.toUtf8().constData());
  QVERIFY(pResponse);
  QCOMPARE(int(pResponse->type), type);
  QCOMPARE(responseString(pResponse), expected);
  delete pResponse;
}

void GDBMIParserTest::listTypes()
{
  GDBMIResponse *pResponse = parseGDBOutput("^done,a=[],b=[\"1\"],c=[x=\"1\"]");
  QVERIFY(pResponse);
  std::vector<GDBMIList::ListType> types;
  for (const GDBMIResult *pResult : pResponse->miResultRecord->miResultsList) {
    QCOMPARE(pResult->miValue->type, GDBMIValue::ListValue);
    types.push_back(pResult->miValue->miList->type);
  }
  QCOMPARE(types, std::vector<GDBMIList::ListType>({GDBMIList::NoneList, GDBMIList::ValuesList, GDBMIList::ResultsList}));
  delete pResponse;
}

void GDBMIParserTest::parseError_data()
{
  QTest::addColumn<QString>("output");

  QTest::newRow("missing value") << "^done,x=";
  QTest::newRow("unterminated string") << "^done,x=\"abc";
  QTest::newRow("unterminated tuple") << "^done,x={a=\"1\"";
  QTest::newRow("missing class") << "*** error";
  QTest::newRow("unquoted stream") << "~text";
}

void GDBMIParserTest::parseError()
{
  QFETCH(QString, output);

  QVERIFY(!parseGDBOutput(output.toUtf8().constData()));
  std::list<std::string> errors = getParserErrorsList();
  QCOMPARE(errors.size(), size_t(2));
  QCOMPARE(QString::fromStdString(errors.back()), output);
  clearParserErrorsList();
}

QTEST_APPLESS_MAIN(GDBMIParserTest)

#include "GDBMIParserTest.moc"
