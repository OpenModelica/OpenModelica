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

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#include "GDBMIParser.h"

#include <cctype>
#include <cstdlib>

namespace GDBMIParser {
GDBMIValue::GDBMIValue()
{
  type = GDBMIValue::NoneValue;
  value = "";
  miTuple = 0;
  miList = 0;
}

GDBMIValue::~GDBMIValue()
{
  if (miTuple) delete miTuple;
  if (miList) delete miList;
}

GDBMITuple::~GDBMITuple()
{
  /* Delete the GDBMIResultList */
  GDBMIResultList::iterator resultsListiterator;
  for (resultsListiterator = miResultsList.begin(); resultsListiterator != miResultsList.end(); ++resultsListiterator)
  {
    delete *resultsListiterator;
  }
  miResultsList.clear();
}

GDBMIList::GDBMIList()
{
  type = GDBMIList::NoneList;
}

GDBMIList::~GDBMIList()
{
  /* Delete the GDBMIValueList */
  GDBMIValueList::iterator valuesListiterator;
  for (valuesListiterator = miValuesList.begin(); valuesListiterator != miValuesList.end(); ++valuesListiterator)
  {
    delete *valuesListiterator;
  }
  miValuesList.clear();
  /* Delete the GDBMIResultList */
  GDBMIResultList::iterator resultsListiterator;
  for (resultsListiterator = miResultsList.begin(); resultsListiterator != miResultsList.end(); ++resultsListiterator)
  {
    delete *resultsListiterator;
  }
  miResultsList.clear();
}

GDBMIResult::GDBMIResult()
{
  variable = "";
  miValue = 0;
}

GDBMIResult::~GDBMIResult()
{
  if (miValue) delete miValue;
}

GDBMIResultRecord::GDBMIResultRecord()
{
  token = -1;
  cls = "";
  consoleStreamOutput = "";
  logStreamOutput = "";
}

GDBMIResultRecord::~GDBMIResultRecord()
{
  GDBMIResultList::iterator it;
  for (it = miResultsList.begin(); it != miResultsList.end(); ++it)
  {
    delete *it;
  }
}

GDBMIOutOfBandRecord::GDBMIOutOfBandRecord()
{
  type = GDBMIOutOfBandRecord::NoneRecord;
  miResultRecord = 0;
  miStreamRecord = 0;
}

GDBMIOutOfBandRecord::~GDBMIOutOfBandRecord()
{
  if (miResultRecord) delete miResultRecord;
  if (miStreamRecord) delete miStreamRecord;
}

GDBMIResponse::GDBMIResponse()
{
  type = GDBMIResponse::NoneResponse;
  miResultRecord = 0;
}

GDBMIResponse::~GDBMIResponse()
{
  /* Delete the GDBMIOutOfBandRecordList */
  GDBMIOutOfBandRecordList::iterator outOfBandRecordIterator;
  for (outOfBandRecordIterator = miOutOfBandRecordList.begin(); outOfBandRecordIterator != miOutOfBandRecordList.end(); ++outOfBandRecordIterator)
  {
    delete *outOfBandRecordIterator;
  }
  miOutOfBandRecordList.clear();
  /* Delete the GDBMIResultRecord */
  if (miResultRecord) delete miResultRecord;
}

static std::list<std::string> parserErrorsList;

bool printGDBMIResponse(GDBMIResponse *miResponse)
{
  if (miResponse->type == GDBMIResponse::OutOfBandRecordResponse)
  {
    printGDBMIOutOfBandRecordList(miResponse->miOutOfBandRecordList);
    return true;
  }
  else if (miResponse->type == GDBMIResponse::ResultRecordResponse)
  {
    printGDBMIResultRecord(miResponse->miResultRecord);
    return true;
  }
  else
  {
    return false;
  }
}

void printGDBMIOutOfBandRecordList(GDBMIOutOfBandRecordList miOutOfBandRecordList)
{
  GDBMIOutOfBandRecordList::iterator it;
  for (it = miOutOfBandRecordList.begin(); it != miOutOfBandRecordList.end(); ++it)
  {
    printGDBMIOutOfBandRecord(*it);
    if (it != --miOutOfBandRecordList.end())
      fprintf(stdout, ",");fflush(NULL);
  }
}

void printGDBMIOutOfBandRecord(GDBMIOutOfBandRecord *miOutOfBandRecord)
{
  if (miOutOfBandRecord->type == GDBMIOutOfBandRecord::AsyncRecord)
  {
    printGDBMIResultRecord(miOutOfBandRecord->miResultRecord);
  }
  else if (miOutOfBandRecord->type == GDBMIOutOfBandRecord::StreamRecord)
  {
    printStreamRecord(miOutOfBandRecord->miStreamRecord);
  }
}

void printStreamRecord(GDBMIStreamRecord *miStreamRecord)
{
  fprintf(stdout, "%s", miStreamRecord->value.c_str());fflush(NULL);
}

void printGDBMIResultRecord(GDBMIResultRecord *miResultRecord)
{
  fprintf(stdout, "%d,%s,", miResultRecord->token, miResultRecord->cls.c_str());fflush(NULL);
  printGDBMIResultList(miResultRecord->miResultsList);
}

void printGDBMIResultList(GDBMIResultList miResultsList)
{
  GDBMIResultList::iterator it;
  for (it = miResultsList.begin(); it != miResultsList.end(); ++it)
  {
    printGDBMIResult(*it);
    if (it != --miResultsList.end())
      fprintf(stdout, ",");fflush(NULL);
  }
}

void printGDBMIResult(GDBMIResult *miResult)
{
  fprintf(stdout, "%s=", miResult->variable.c_str());fflush(NULL);
  printGDBMIValue(miResult->miValue);
}

void printGDBMIValue(GDBMIValue *miValue)
{
  if (miValue->type == GDBMIValue::ConstantValue)
  {
    fprintf(stdout, "%s", miValue->value.c_str());fflush(NULL);
  }
  else if (miValue->type == GDBMIValue::TupleValue)
  {
    printGDBMITuple(miValue->miTuple);
  }
  else if (miValue->type == GDBMIValue::ListValue)
  {
    printGDBMIList(miValue->miList);
  }
}

void printGDBMITuple(GDBMITuple *miTuple)
{
  GDBMIResultList::iterator resultsListiterator;
  fprintf(stdout, "{");fflush(NULL);
  for (resultsListiterator = miTuple->miResultsList.begin(); resultsListiterator != miTuple->miResultsList.end(); ++resultsListiterator)
  {
    GDBMIResult *pGDBMIResult = (*resultsListiterator);
    GDBMIValue *pGDBMIValue = pGDBMIResult->miValue;
    if (pGDBMIValue->type == GDBMIValue::ConstantValue)
    {
      fprintf(stdout, "%s=%s", pGDBMIResult->variable.c_str(), pGDBMIValue->value.c_str());fflush(NULL);
    }
    else
    {
      fprintf(stdout, "%s=", pGDBMIResult->variable.c_str());fflush(NULL);
      printGDBMIValue(pGDBMIValue);
    }
    if (resultsListiterator != --miTuple->miResultsList.end())
      fprintf(stdout, ",");fflush(NULL);
  }
  fprintf(stdout, "}");fflush(NULL);
}

void printGDBMIList(GDBMIList *miList)
{
  if (miList->type == GDBMIList::ValuesList)
  {
    GDBMIValueList::iterator it;
    fprintf(stdout, "[");fflush(NULL);
    for (it = miList->miValuesList.begin(); it != miList->miValuesList.end(); ++it)
    {
      printGDBMIValue(*it);
      if (it != --miList->miValuesList.end())
        fprintf(stdout, ",");fflush(NULL);
    }
    fprintf(stdout, "]");fflush(NULL);
  }
  else if (miList->type == GDBMIList::ResultsList)
  {
    GDBMIResultList::iterator it;
    fprintf(stdout, "[");fflush(NULL);
    for (it = miList->miResultsList.begin(); it != miList->miResultsList.end(); ++it)
    {
      printGDBMIResult(*it);
      if (it != --miList->miResultsList.end())
        fprintf(stdout, ",");fflush(NULL);
    }
    fprintf(stdout, "]");fflush(NULL);
  }
}

std::list<std::string> getParserErrorsList()
{
  return parserErrorsList;
}

void clearParserErrorsList()
{
  parserErrorsList.clear();
}

namespace {

/* Recursive descent parser for one line of GDB/MI output, see
 * https://sourceware.org/gdb/current/onlinedocs/gdb.html/GDB_002fMI-Output-Syntax.html
 * Constants and stream records keep their quotes and escapes.
 */
class Parser
{
public:
  explicit Parser(const char *data) : mStart(data), mPos(data) {}
  GDBMIResponse* parseOutput();
  std::string mError;
private:
  const char *mStart;
  const char *mPos;

  bool fail(const char *expected)
  {
    std::stringstream errorStr;
    errorStr << "GDB/MI parse error at offset " << (mPos - mStart) << ": expected " << expected;
    mError = errorStr.str();
    return false;
  }
  bool expect(char c, const char *expected)
  {
    if (*mPos != c) {
      return fail(expected);
    }
    ++mPos;
    return true;
  }
  bool accept(char c)
  {
    if (*mPos != c) {
      return false;
    }
    ++mPos;
    return true;
  }
  void skipNewline()
  {
    if (mPos[0] == '\n') {
      mPos += 1;
    } else if (mPos[0] == '\r' && mPos[1] == '\n') {
      mPos += 2;
    }
  }
  bool parseIdentifier(std::string &identifier);
  bool parseCString(std::string &str);
  bool parseRecord(GDBMIResultRecord *pRecord);
  bool parseResult(GDBMIResult *pResult);
  bool parseValue(GDBMIValue *pValue);
  bool parseTuple(GDBMITuple *pTuple);
  bool parseList(GDBMIList *pList);
};

bool Parser::parseIdentifier(std::string &identifier)
{
  const char *start = mPos;
  if (*mPos != '_' && !isalpha((unsigned char)*mPos)) {
    return fail("identifier");
  }
  while (*mPos == '_' || *mPos == '-' || isalnum((unsigned char)*mPos)) {
    ++mPos;
  }
  identifier.assign(start, mPos - start);
  return true;
}

bool Parser::parseCString(std::string &str)
{
  const char *start = mPos;
  if (!expect('"', "string")) {
    return false;
  }
  for (;;) {
    switch (*mPos) {
      case '"':
        ++mPos;
        str.assign(start, mPos - start);
        return true;
      case '\\':
        if (mPos[1] != '\0') {
          ++mPos;
        }
        break;
      case '\0':
      case '\n':
      case '\r':
        return fail("closing quote");
    }
    ++mPos;
  }
}

bool Parser::parseRecord(GDBMIResultRecord *pRecord)
{
  if (!parseIdentifier(pRecord->cls)) {
    return false;
  }
  while (accept(',')) {
    GDBMIResult *pResult = new GDBMIResult;
    pRecord->miResultsList.push_back(pResult);
    if (!parseResult(pResult)) {
      return false;
    }
  }
  return true;
}

bool Parser::parseResult(GDBMIResult *pResult)
{
  if (!parseIdentifier(pResult->variable) || !expect('=', "'='")) {
    return false;
  }
  pResult->miValue = new GDBMIValue;
  return parseValue(pResult->miValue);
}

bool Parser::parseValue(GDBMIValue *pValue)
{
  switch (*mPos) {
    case '"':
      pValue->type = GDBMIValue::ConstantValue;
      return parseCString(pValue->value);
    case '{':
      pValue->type = GDBMIValue::TupleValue;
      pValue->miTuple = new GDBMITuple;
      return parseTuple(pValue->miTuple);
    case '[':
      pValue->type = GDBMIValue::ListValue;
      pValue->miList = new GDBMIList;
      return parseList(pValue->miList);
    default:
      return fail("value");
  }
}

bool Parser::parseTuple(GDBMITuple *pTuple)
{
  ++mPos;
  if (accept('}')) {
    return true;
  }
  do {
    GDBMIResult *pResult = new GDBMIResult;
    pTuple->miResultsList.push_back(pResult);
    if (!parseResult(pResult)) {
      return false;
    }
  } while (accept(','));
  return expect('}', "',' or '}'");
}

bool Parser::parseList(GDBMIList *pList)
{
  ++mPos;
  if (accept(']')) {
    return true;
  }
  pList->type = (*mPos == '"' || *mPos == '{' || *mPos == '[') ? GDBMIList::ValuesList : GDBMIList::ResultsList;
  do {
    if (pList->type == GDBMIList::ValuesList) {
      GDBMIValue *pValue = new GDBMIValue;
      pList->miValuesList.push_back(pValue);
      if (!parseValue(pValue)) {
        return false;
      }
    } else {
      GDBMIResult *pResult = new GDBMIResult;
      pList->miResultsList.push_back(pResult);
      if (!parseResult(pResult)) {
        return false;
      }
    }
  } while (accept(','));
  return expect(']', "',' or ']'");
}

/* Output that is not a record, e.g. the output of the program, gives a NoneResponse. */
GDBMIResponse* Parser::parseOutput()
{
  GDBMIResponse *pResponse = new GDBMIResponse;
  bool ok = true;
  for (;;) {
    const char *recordStart = mPos;
    int token = -1;
    if (isdigit((unsigned char)*mPos)) {
      token = atoi(mPos);
      while (isdigit((unsigned char)*mPos)) {
        ++mPos;
      }
    }
    const char c = *mPos;
    if (c == '^') {
      ++mPos;
      pResponse->type = GDBMIResponse::ResultRecordResponse;
      pResponse->miResultRecord = new GDBMIResultRecord;
      pResponse->miResultRecord->token = token;
      ok = parseRecord(pResponse->miResultRecord);
      break;
    } else if (c == '*' || c == '+' || c == '=') {
      ++mPos;
      GDBMIOutOfBandRecord *pRecord = new GDBMIOutOfBandRecord;
      pResponse->miOutOfBandRecordList.push_back(pRecord);
      pResponse->type = GDBMIResponse::OutOfBandRecordResponse;
      pRecord->type = GDBMIOutOfBandRecord::AsyncRecord;
      /* No token: GDBAdapter handles a record with a token as the response to a command. */
      pRecord->miResultRecord = new GDBMIResultRecord;
      if (!(ok = parseRecord(pRecord->miResultRecord))) {
        break;
      }
      skipNewline();
    } else if (token == -1 && (c == '~' || c == '@' || c == '&')) {
      ++mPos;
      GDBMIOutOfBandRecord *pRecord = new GDBMIOutOfBandRecord;
      pResponse->miOutOfBandRecordList.push_back(pRecord);
      pResponse->type = GDBMIResponse::OutOfBandRecordResponse;
      pRecord->type = GDBMIOutOfBandRecord::StreamRecord;
      pRecord->miStreamRecord = new GDBMIStreamRecord;
      pRecord->miStreamRecord->type = c == '~' ? GDBMIStreamRecord::ConsoleStream
                                    : c == '@' ? GDBMIStreamRecord::TargetStream : GDBMIStreamRecord::LogStream;
      if (!(ok = parseCString(pRecord->miStreamRecord->value))) {
        break;
      }
    } else {
      mPos = recordStart;
      break;
    }
  }
  if (!ok) {
    delete pResponse;
    return NULL;
  }
  return pResponse;
}

} // namespace

GDBMIResponse* parseGDBOutput(const char* output)
{
  Parser parser(output);
  parserErrorsList.clear();
  GDBMIResponse *pResponse = parser.parseOutput();
  if (!pResponse) {
    parserErrorsList.push_back(parser.mError);
    parserErrorsList.push_back(output);
  }
  return pResponse;
}
} // namespace GDBMIParser
