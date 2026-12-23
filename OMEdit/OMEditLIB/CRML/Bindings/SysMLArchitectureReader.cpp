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

#include "SysMLArchitectureReader.h"

#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QJsonArray>

namespace CRMLBindings {

namespace {

struct Token {
  enum Kind { Name, Number, String, Symbol };
  Kind mKind = Symbol;
  QString mText;
  int mLine = 0;

  bool is(const char *pSymbol) const {return mKind != String && mText == QLatin1String(pSymbol);}
};

/*! A declaration: the tokens up to its ';' or its body. */
struct Declaration {
  QList<Token> mHeader;
  QList<Declaration> mBody;
};

struct PartDefinition {
  QStringList mSpecializes;
  QJsonObject mDefaults;       // the attribute values of the definition
  QList<Declaration> mParts;   // the part usages of the definition
};

bool fail(QString *pError, int line, const QString &message)
{
  if (pError) *pError = QString("SysML line %1: %2").arg(line).arg(message);
  return false;
}

bool tokenize(const QString &text, QList<Token> &tokens, QString *pError)
{
  static const QStringList symbols = {":>>", "::>", "..", "::", ":>", ":=", "==", "!=", "<=", ">=", "**"};
  int line = 1;
  int i = 0;
  const int n = text.size();
  while (i < n) {
    const QChar c = text.at(i);
    if (c == '\n') {
      ++line;
      ++i;
    } else if (c.isSpace()) {
      ++i;
    } else if (c == '/' && i + 1 < n && text.at(i + 1) == '/') {
      while (i < n && text.at(i) != '\n') ++i;
    } else if (c == '/' && i + 1 < n && text.at(i + 1) == '*') {
      const int end = text.indexOf("*/", i + 2);
      if (end < 0) {
        return fail(pError, line, "the comment is not closed.");
      }
      line += text.mid(i, end - i).count('\n');
      i = end + 2;
      // a documentation or comment body is not a declaration
      if (!tokens.isEmpty() && (tokens.last().is("doc") || tokens.last().is("comment"))) {
        tokens.removeLast();
      }
    } else if (c == '"' || c == '\'') {
      Token token;
      token.mKind = c == '"' ? Token::String : Token::Name;
      token.mLine = line;
      ++i;
      while (i < n && text.at(i) != c) {
        if (text.at(i) == '\\' && i + 1 < n) ++i;
        if (text.at(i) == '\n') ++line;
        token.mText.append(text.at(i++));
      }
      if (i >= n) {
        return fail(pError, token.mLine, "the string or name is not closed.");
      }
      ++i;
      tokens.append(token);
    } else if (c.isLetter() || c == '_') {
      Token token;
      token.mKind = Token::Name;
      token.mLine = line;
      while (i < n && (text.at(i).isLetterOrNumber() || text.at(i) == '_')) token.mText.append(text.at(i++));
      tokens.append(token);
    } else if (c.isDigit() || (c == '.' && i + 1 < n && text.at(i + 1).isDigit())) {
      Token token;
      token.mKind = Token::Number;
      token.mLine = line;
      while (i < n && text.at(i).isDigit()) token.mText.append(text.at(i++));
      // "1..*" is a range, not a number
      if (i + 1 < n && text.at(i) == '.' && text.at(i + 1).isDigit()) {
        token.mText.append(text.at(i++));
        while (i < n && text.at(i).isDigit()) token.mText.append(text.at(i++));
      }
      if (i < n && (text.at(i) == 'e' || text.at(i) == 'E')) {
        int j = i + 1;
        if (j < n && (text.at(j) == '+' || text.at(j) == '-')) ++j;
        if (j < n && text.at(j).isDigit()) {
          token.mText.append(text.mid(i, j - i));
          i = j;
          while (i < n && text.at(i).isDigit()) token.mText.append(text.at(i++));
        }
      }
      tokens.append(token);
    } else {
      Token token;
      token.mLine = line;
      token.mText = c;
      for (const QString &symbol : symbols) {
        if (text.mid(i, symbol.size()) == symbol) {
          token.mText = symbol;
          break;
        }
      }
      i += token.mText.size();
      tokens.append(token);
    }
  }
  return true;
}

/*! Parses declarations up to the closing brace of the enclosing body, which is left in place. */
bool parseDeclarations(const QList<Token> &tokens, int &position, QList<Declaration> &declarations, QString *pError)
{
  while (position < tokens.size() && !tokens.at(position).is("}")) {
    Declaration declaration;
    int depth = 0;
    bool closed = false;
    while (position < tokens.size() && !closed) {
      const Token &token = tokens.at(position);
      if (token.is("(") || token.is("[")) {
        ++depth;
      } else if (token.is(")") || token.is("]")) {
        --depth;
      } else if (depth == 0 && token.is(";")) {
        ++position;
        break;
      } else if (depth == 0 && token.is("{")) {
        ++position;
        if (!parseDeclarations(tokens, position, declaration.mBody, pError)) {
          return false;
        }
        if (position >= tokens.size()) {
          return fail(pError, token.mLine, "the body opened here is not closed.");
        }
        ++position;
        closed = true;
        continue;
      } else if (depth == 0 && token.is("}")) {
        break; // an expression at the end of a body
      }
      declaration.mHeader.append(token);
      ++position;
    }
    if (!declaration.mHeader.isEmpty() || !declaration.mBody.isEmpty()) {
      declarations.append(declaration);
    }
  }
  return true;
}

/*! The header without visibility, direction and the other prefixes of a declaration. */
QList<Token> withoutPrefixes(QList<Token> header)
{
  static const QStringList prefixes = {"private", "public", "protected", "abstract", "variation", "readonly", "derived", "end",
                                       "ref", "in", "out", "inout", "individual", "constant"};
  while (!header.isEmpty()) {
    if (header.first().mKind == Token::Name && prefixes.contains(header.first().mText)) {
      header.removeFirst();
    } else if (header.first().is("#") && header.size() > 1) {
      header.removeFirst();
      header.removeFirst();
    } else {
      break;
    }
  }
  return header;
}

/*! Reads a qualified name at position and returns its last segment. */
QString qualifiedName(const QList<Token> &header, int &position)
{
  QString name;
  while (position < header.size() && header.at(position).mKind == Token::Name) {
    name = header.at(position++).mText;
    if (position < header.size() && header.at(position).is("::")) {
      ++position;
    } else {
      break;
    }
  }
  return name;
}

QString scalarType(const QString &type)
{
  if (type == "Natural" || type == "Positive") {
    return "Integer";
  }
  if (type == "Rational" || type == "Number") {
    return "Real";
  }
  return type;
}

bool parseValue(const QList<Token> &header, int &position, QJsonValue &value)
{
  if (position >= header.size()) {
    return false;
  }
  const Token &token = header.at(position);
  if (token.is("(")) {
    QJsonArray array;
    ++position;
    while (position < header.size() && !header.at(position).is(")")) {
      QJsonValue item;
      if (!parseValue(header, position, item)) {
        return false;
      }
      array.append(item);
      if (position < header.size() && header.at(position).is(",")) {
        ++position;
      }
    }
    if (position >= header.size()) {
      return false;
    }
    ++position;
    value = array;
    return true;
  }
  if (token.is("-") || token.is("+")) {
    ++position;
    QJsonValue operand;
    if (!parseValue(header, position, operand) || !operand.isDouble()) {
      return false;
    }
    value = token.is("-") ? -operand.toDouble() : operand.toDouble();
    return true;
  }
  ++position;
  if (token.mKind == Token::String) {
    value = token.mText;
  } else if (token.mKind == Token::Number) {
    value = token.mText.toDouble();
  } else if (token.is("true") || token.is("false")) {
    value = token.is("true");
  } else {
    return false;
  }
  return true;
}

/*! The parts of a feature declaration (attribute or part usage). */
struct Feature {
  QString mName;
  QString mType;
  QStringList mDims;
  bool mHasValue = false;
  QJsonValue mValue;
};

/*! Reads the declaration of a feature, after its keyword. A value that is not a literal is left out. */
Feature parseFeature(const QList<Token> &header, int position)
{
  Feature feature;
  if (position < header.size() && (header.at(position).is(":>>") || header.at(position).is("redefines"))) {
    ++position;
  }
  feature.mName = qualifiedName(header, position);
  while (position < header.size()) {
    const Token &token = header.at(position);
    if (token.is(":") || token.is("by")) {
      ++position;
      feature.mType = qualifiedName(header, position);
    } else if (token.is(":>>") || token.is("redefines")) {
      ++position;
      const QString redefined = qualifiedName(header, position);
      if (feature.mName.isEmpty()) feature.mName = redefined;
    } else if (token.is(":>") || token.is("subsets") || token.is("::>") || token.is("references")) {
      ++position;
      qualifiedName(header, position);
    } else if (token.is("[")) {
      QStringList bounds;
      for (++position; position < header.size() && !header.at(position).is("]"); ++position) {
        bounds.append(header.at(position).mText);
      }
      ++position;
      const QString upper = bounds.isEmpty() ? QString("1") : bounds.last();
      if (upper == "*") {
        feature.mDims = QStringList{":"};
      } else if (upper != "1" || bounds.size() == 1) {
        feature.mDims = upper == "1" ? QStringList() : QStringList{upper};
      } else {
        feature.mDims = QStringList{":"}; // [0..1]
      }
    } else if (token.is("=") || token.is(":=")) {
      ++position;
      feature.mHasValue = parseValue(header, position, feature.mValue) && position == header.size();
      break;
    } else {
      ++position; // ordered, nonunique, default, ...
    }
  }
  return feature;
}

bool isAttribute(const QList<Token> &header)
{
  return !header.isEmpty() && (header.first().is("attribute") || header.first().is(":>>") || header.first().is("redefines"));
}

bool isPartUsage(const QList<Token> &header)
{
  return header.size() > 1 && (header.first().is("part") || header.first().is("item")) && !header.at(1).is("def");
}

bool hasMetadata(const Declaration &declaration, const char *pName)
{
  for (const Declaration &member : declaration.mBody) {
    const QList<Token> &header = member.mHeader;
    if (header.size() >= 2 && (header.first().is("@") || header.first().is("metadata")) && header.last().is(pName)) {
      return true;
    }
  }
  return false;
}

/*! The number of columns n of the constraint size(attribute) % n == 0, or 0. */
int tableColumns(const Declaration &constraint, QString &attribute)
{
  QList<Token> expression = constraint.mHeader;
  for (const Declaration &member : constraint.mBody) {
    if (!member.mHeader.isEmpty() && member.mHeader.first().is("size")) {
      expression = member.mHeader;
    }
  }
  while (!expression.isEmpty() && !expression.first().is("size")) {
    expression.removeFirst();
  }
  if (expression.size() == 8 && expression.at(1).is("(") && expression.at(2).mKind == Token::Name && expression.at(3).is(")")
      && expression.at(4).is("%") && expression.at(5).mKind == Token::Number && expression.at(6).is("==") && expression.at(7).is("0")) {
    attribute = expression.at(2).mText;
    return expression.at(5).mText.toInt();
  }
  return 0;
}

class Reader
{
public:
  Reader(ArchitectureModel &architecture) : mArchitecture(architecture) {}

  void read(const QList<Declaration> &declarations)
  {
    collect(declarations);
    if (mArchitecture.mSourceKind.isEmpty()) {
      mArchitecture.mSourceKind = "sysmlv2";
    }
    if (mTopLevelParts.size() == 1) {
      // the system: its parts are the elements
      const Feature system = parseFeature(withoutPrefixes(mTopLevelParts.first().mHeader), 1);
      mArchitecture.mName = system.mName;
      addParts(partsOf(system.mType) + mTopLevelParts.first().mBody, QString());
    } else {
      addParts(mTopLevelParts, QString());
    }
    // tables are written row by row
    for (ArchitectureElement &element : mArchitecture.mElements) {
      for (const QString &name : element.mValues.keys()) {
        const ArchitectureAttribute *pAttribute = mArchitecture.findAttribute(element.mType, name);
        const QJsonArray flat = element.mValues.value(name).toArray();
        const int columns = pAttribute && pAttribute->mDims.size() == 2 ? pAttribute->mDims.at(1).toInt() : 0;
        if (columns > 0 && !flat.isEmpty() && !flat.first().isArray() && flat.size() % columns == 0) {
          QJsonArray rows;
          for (int i = 0; i < flat.size(); i += columns) {
            QJsonArray row;
            for (int j = 0; j < columns; ++j) row.append(flat.at(i + j));
            rows.append(row);
          }
          element.mValues.insert(name, rows);
        }
      }
    }
  }

private:
  ArchitectureModel &mArchitecture;
  QHash<QString, PartDefinition> mDefinitions;
  QList<Declaration> mTopLevelParts;

  /*! The definitions, the top level parts and the source of the packages. */
  void collect(const QList<Declaration> &declarations)
  {
    for (const Declaration &declaration : declarations) {
      const QList<Token> header = withoutPrefixes(declaration.mHeader);
      if (header.isEmpty()) {
        continue;
      }
      if ((header.first().is("package") || header.first().is("library")) && header.size() > 1) {
        if (mArchitecture.mName.isEmpty()) {
          mArchitecture.mName = header.last().mText;
        }
        collect(declaration.mBody);
      } else if (header.size() > 2 && header.first().is("part") && header.at(1).is("def")) {
        addDefinition(header, declaration);
      } else if (isPartUsage(header)) {
        mTopLevelParts.append(declaration);
      } else if (header.size() >= 2 && header.first().is("@") && header.at(1).is("ArchitectureSource")) {
        for (const Declaration &member : declaration.mBody) {
          const Feature kind = parseFeature(withoutPrefixes(member.mHeader), isAttribute(member.mHeader) && member.mHeader.first().is("attribute") ? 1 : 0);
          if (kind.mName == "kind" && kind.mValue.isString()) {
            mArchitecture.mSourceKind = kind.mValue.toString();
          }
        }
      }
    }
  }

  void addDefinition(const QList<Token> &header, const Declaration &declaration)
  {
    ArchitectureType type;
    PartDefinition definition;
    int position = 2;
    type.mName = qualifiedName(header, position);
    while (position < header.size()) {
      if (header.at(position).mKind == Token::Name && !header.at(position).is("specializes")) {
        type.mSpecializes.append(qualifiedName(header, position));
      } else {
        ++position;
      }
    }
    definition.mSpecializes = type.mSpecializes;
    for (const Declaration &member : declaration.mBody) {
      const QList<Token> memberHeader = withoutPrefixes(member.mHeader);
      if (isAttribute(memberHeader)) {
        const bool redefinition = !memberHeader.first().is("attribute") || (memberHeader.size() > 1 && (memberHeader.at(1).is(":>>") || memberHeader.at(1).is("redefines")));
        const Feature feature = parseFeature(memberHeader, memberHeader.first().is("attribute") ? 1 : 0);
        if (feature.mHasValue) {
          definition.mDefaults.insert(feature.mName, feature.mValue);
        }
        if (!redefinition || !feature.mType.isEmpty()) {
          ArchitectureAttribute attribute;
          attribute.mName = feature.mName;
          attribute.mType = scalarType(feature.mType);
          attribute.mDims = feature.mDims;
          attribute.mExternal = hasMetadata(member, "External");
          type.mAttributes.append(attribute);
        }
      } else if (isPartUsage(memberHeader)) {
        definition.mParts.append(member);
      }
    }
    for (const Declaration &member : declaration.mBody) {
      QString name;
      const int columns = member.mHeader.isEmpty() ? 0 : tableColumns(member, name);
      for (ArchitectureAttribute &attribute : type.mAttributes) {
        if (columns > 0 && attribute.mName == name && attribute.mDims == QStringList{":"}) {
          attribute.mDims = QStringList{":", QString::number(columns)};
        }
      }
    }
    mArchitecture.mTypes.append(type);
    mDefinitions.insert(type.mName, definition);
  }

  /*! The part usages of a definition, those of the definitions it specializes first. */
  QList<Declaration> partsOf(const QString &type, int depth = 0) const
  {
    QList<Declaration> parts;
    if (!mDefinitions.contains(type) || depth > 32) {
      return parts;
    }
    const PartDefinition &definition = mDefinitions[type];
    for (const QString &base : definition.mSpecializes) {
      parts.append(partsOf(base, depth + 1));
    }
    parts.append(definition.mParts);
    return parts;
  }

  QJsonObject defaultsOf(const QString &type, int depth = 0) const
  {
    QJsonObject values;
    if (!mDefinitions.contains(type) || depth > 32) {
      return values;
    }
    const PartDefinition &definition = mDefinitions[type];
    for (const QString &base : definition.mSpecializes) {
      const QJsonObject inherited = defaultsOf(base, depth + 1);
      for (const QString &name : inherited.keys()) values.insert(name, inherited.value(name));
    }
    for (const QString &name : definition.mDefaults.keys()) values.insert(name, definition.mDefaults.value(name));
    return values;
  }

  void addParts(const QList<Declaration> &parts, const QString &prefix, int depth = 0)
  {
    for (const Declaration &part : parts) {
      const QList<Token> header = withoutPrefixes(part.mHeader);
      if (!isPartUsage(header) || depth > 32) {
        continue;
      }
      const Feature feature = parseFeature(header, 1);
      if (feature.mName.isEmpty()) {
        continue;
      }
      ArchitectureElement element;
      element.mName = prefix + feature.mName;
      element.mType = feature.mType;
      element.mValues = defaultsOf(feature.mType);
      for (const Declaration &member : part.mBody) {
        const QList<Token> memberHeader = withoutPrefixes(member.mHeader);
        if (isAttribute(memberHeader)) {
          const Feature value = parseFeature(memberHeader, memberHeader.first().is("attribute") ? 1 : 0);
          if (value.mHasValue) {
            element.mValues.insert(value.mName, value.mValue);
          }
        }
      }
      mArchitecture.mElements.append(element);
      addParts(partsOf(feature.mType) + part.mBody, element.mName + ".", depth + 1);
    }
  }
};

} // namespace

bool readSysMLArchitecture(const QString &text, ArchitectureModel &architecture, QString *pError)
{
  QList<Token> tokens;
  QList<Declaration> declarations;
  int position = 0;
  if (!tokenize(text, tokens, pError) || !parseDeclarations(tokens, position, declarations, pError)) {
    return false;
  }
  if (position < tokens.size()) {
    return fail(pError, tokens.at(position).mLine, "'}' without a body.");
  }
  architecture = ArchitectureModel();
  Reader(architecture).read(declarations);
  if (architecture.mTypes.isEmpty() && architecture.mElements.isEmpty()) {
    if (pError) *pError = QString("The SysML model has no part definitions and no parts.");
    return false;
  }
  return true;
}

bool readArchitectureFile(const QString &fileName, ArchitectureModel &architecture, QString *pError)
{
  if (QFileInfo(fileName).suffix().compare("sysml", Qt::CaseInsensitive) != 0) {
    QJsonObject json;
    return readJsonFile(fileName, json, pError) && architecture.fromJson(json, pError);
  }
  QFile file(fileName);
  if (!file.open(QIODevice::ReadOnly)) {
    if (pError) *pError = QString("Cannot open %1: %2").arg(fileName, file.errorString());
    return false;
  }
  return readSysMLArchitecture(QString::fromUtf8(file.readAll()), architecture, pError);
}

} // namespace CRMLBindings
