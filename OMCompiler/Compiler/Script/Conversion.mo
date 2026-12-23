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

encapsulated package Conversion
protected
  import Absyn;
  import AbsynUtil;
  import Dump;
  import Error;
  import Flags;
  import GlobalScript;
  import GlobalScriptDump;
  import List;
  import Parser;
  import System;
  import UnorderedMap;
  import UnorderedSet;
  import Util;
  import MetaModelica.Dangerous.*;

  uniontype ConversionRule
    record CLASS "convertClass"
      list<String> newPath;
    end CLASS;

    record CLASS_IF "convertClassIf (not yet implemented)"

    end CLASS_IF;

    record ELEMENT "convertElement"
      String oldName;
      list<String> newName;
    end ELEMENT;

    record MODIFIERS "convertModifiers"
      list<Absyn.ElementArg> oldMods;
      list<Absyn.ElementArg> newMods;
      Boolean simplify;
      SourceInfo info;
    end MODIFIERS;

    record MESSAGE "convertMessage"
      String message;
      Option<String> oldElement;
    end MESSAGE;
  end ConversionRule;

  type RuleList = list<ConversionRule>;
  type OptRule = Option<ConversionRule>;
  type RuleTable = UnorderedMap<String, OptRule>;

  uniontype ConversionRules
    "Structure used to store conversion rules. Each node corresponds to one
     class, and each node has a map of child nodes and the rules for the class.
     So e.g. convertClass('A.B', 'A.C') becomes
     A(nodes = {B(nodes = {}, classRule = convertClass(A.C))})"
    record CONVERSION_RULES
      Integer depth "The number of names in the path of the class";
      UnorderedMap<String, ConversionRules> nodes;
      Option<ConversionRule> classRule "convertClass or convertMessage";
      RuleTable elements "The rules for an element name, e.g. 'x.a'. There is also an entry for 'x', without a rule if it has none";
      list<ConversionRule> modifiers;
    end CONVERSION_RULES;

    function newNode
      input Integer depth = 0;
      output ConversionRules node;
    algorithm
      node := CONVERSION_RULES(depth, UnorderedMap.new<ConversionRules>(stringHashDjb2, stringEq), NONE(),
        UnorderedMap.new<OptRule>(stringHashDjb2, stringEq), {});
    end newNode;
  end ConversionRules;

  // Used to specify which arguments to the conversion functions can be vectorized.
  type ArgType = enumeration(SCALAR, ARRAY);
  constant list<ArgType> CONVERT_CLASS_TYPE    = {ArgType.SCALAR, ArgType.SCALAR};
  constant list<ArgType> CONVERT_CLASS_IF_TYPE = {ArgType.SCALAR, ArgType.SCALAR, ArgType.SCALAR, ArgType.SCALAR};
  constant list<ArgType> CONVERT_ELEMENT_TYPE  = {ArgType.SCALAR, ArgType.SCALAR, ArgType.SCALAR};
  constant list<ArgType> CONVERT_MODIFIER_TYPE = {ArgType.SCALAR, ArgType.ARRAY,  ArgType.ARRAY,  ArgType.SCALAR};
  constant list<ArgType> CONVERT_MESSAGE_TYPE  = {ArgType.SCALAR, ArgType.SCALAR, ArgType.SCALAR};

  uniontype ImportData
    record IMPORT_DATA
      Absyn.Path path "The full name before conversion";
      Boolean renamed "True for named imports, whose name is kept";
    end IMPORT_DATA;
  end ImportData;

  uniontype Scope
    "The names declared in a class in the package to convert, before conversion."
    record SCOPE
      String name;
      String fullName;
      UnorderedMap<String, Scope> classes;
      UnorderedMap<String, Absyn.Path> components "The types of the components";
      UnorderedSet<String> redeclared "The names that replace inherited elements";
      UnorderedMap<String, ImportData> imports;
      list<Absyn.Path> unqualifiedImports;
      list<Absyn.Path> baseClasses;
      Boolean isClassExtends;
      Boolean isEncapsulated;
    end SCOPE;
  end Scope;

  uniontype NameInfo
    "What a name in the package to convert refers to. The scopes are ordered from
     the innermost one and outwards."
    record LOCAL_CLASS
      String name "The name after conversion";
      list<Scope> scopes "The scope of the class and the scopes around it";
    end LOCAL_CLASS;

    record LOCAL_COMPONENT
      String name "The name after conversion";
      Absyn.Path ty;
      list<Scope> scopes "The scopes to look up the type in";
    end LOCAL_COMPONENT;

    record LIBRARY_NAME
      list<String> path "The full name before conversion";
      Option<list<String>> base "The part of the converted full name that is implied, e.g. by an import";
      list<String> prefix "What is written instead of the base";
    end LIBRARY_NAME;

    record UNKNOWN_NAME end UNKNOWN_NAME;
  end NameInfo;

  type NameInfoList = list<NameInfo>;
  type OptNameInfoList = Option<NameInfoList>;
  type NameTable = UnorderedMap<String, NameInfo>;
  type Names = list<String>;
  type NamesList = list<Names>;
  type ArgList = list<Absyn.ElementArg>;
  type OptArg = Option<Absyn.ElementArg>;

  uniontype Cache
    "Results of lookups in the scopes, by the full name of the class."
    record CACHE
      UnorderedMap<String, OptNameInfoList> baseClasses "NONE() while they are being looked up";
      UnorderedMap<String, NameTable> inherited;
      UnorderedMap<String, NamesList> libraryClasses;
    end CACHE;
  end Cache;

  uniontype Env
    record ENV
      list<Scope> scopes "Innermost first, the last one contains the package to convert";
      NameTable names "The names that have been looked up in the scopes";
      Cache cache;
    end ENV;
  end Env;

  uniontype MovedModifier
    "A modifier that doesn't belong in the same element after the conversion."
    record MOVED_MODIFIER
      list<String> path "The full name of the modified element after conversion";
      Absyn.ElementArg arg;
    end MOVED_MODIFIER;
  end MovedModifier;

public
  function convertPackage
    "Converts a package using the given conversion script file."
    input output Absyn.Class cls;
    input String scriptFile;
  protected
    ConversionRules rules;
    list<GlobalScript.Statement> stmts;
  algorithm
    stmts := loadScript(scriptFile);
    rules := ConversionRules.newNode();
    rules := parseRules(stmts, rules);

    if Flags.isSet(Flags.DUMP_CONVERSION_RULES) then
      dumpRules(rules);
    end if;

    cls := convertClass(cls, rules, classEnv(cls, newEnv(cls)));
  end convertPackage;

protected
  function loadScript
    "Loads and parses a script file into a list of statements."
    input String scriptFile;
    output list<GlobalScript.Statement> stmts;
  algorithm
    GlobalScript.Statements.ISTMTS(interactiveStmtLst = stmts) :=
      Parser.parsestringexp(addSemicolons(System.readFile(scriptFile)), infoFilename = scriptFile);
  end loadScript;

  function addSemicolons
    "It's not required to end conversion statements with a semicolon, so to be
     able to use the normal parser we add semicolons where necessary."
    input output String script;
  protected
    list<String> chars = stringListStringChar(script), res = {};
    String c, next, state = "";
    Integer depth = 0;
    Boolean ended = false "True after a statement, until something else follows";
  algorithm
    while not listEmpty(chars) loop
      c :: chars := chars;
      next := if listEmpty(chars) then "" else listHead(chars);

      if state == "string" then
        if c == "\\" and not listEmpty(chars) then
          res := c :: res;
          c :: chars := chars;
        elseif c == "\"" then
          state := "";
        end if;
      elseif state == "line comment" then
        state := if c == "\n" then "" else state;
      elseif state == "block comment" then
        if c == "*" and next == "/" then
          res := c :: res;
          c :: chars := chars;
          state := "";
        end if;
      elseif c == "/" and next == "/" then
        state := "line comment";
      elseif c == "/" and next == "*" then
        res := c :: res;
        c :: chars := chars;
        state := "block comment";
      elseif not (c == " " or c == "\t" or c == "\r" or c == "\n") then
        c := if ended and c == ";" then "" else c;
        ended := false;

        if c == "\"" then
          state := "string";
        elseif c == "(" then
          depth := depth + 1;
        elseif c == ")" then
          depth := depth - 1;
          ended := depth == 0;
          c := if ended then ");" else c;
        end if;
      end if;

      res := c :: res;
    end while;

    script := stringAppendList(listReverseInPlace(res));
  end addSemicolons;

  function parseRules
    "Converts a list of statements into conversion rules and inserts them into
     the conversion rules structure."
    input list<GlobalScript.Statement> stmts;
    input output ConversionRules rules;
  algorithm
    for stmt in stmts loop
      rules := parseRule(stmt, rules);
    end for;
  end parseRules;

  function parseRule
    "Converts a statement into a conversion rule and insert it into the
     conversion rules structure."
    input GlobalScript.Statement stmt;
    input output ConversionRules rules;
  protected
    partial function ParseFn
      input list<Absyn.Exp> args;
      input SourceInfo info;
      input output ConversionRules rules;
    end ParseFn;

    String fn_name;
    list<Absyn.Exp> args;
    ParseFn parse_fn;
    list<ArgType> fn_type;
  algorithm
    () := match stmt
      case GlobalScript.Statement.IEXP(exp = Absyn.Exp.CALL(
          function_ = Absyn.ComponentRef.CREF_IDENT(name = fn_name),
          functionArgs = Absyn.FunctionArgs.FUNCTIONARGS(args = args, argNames = {})))
        algorithm
          (parse_fn, fn_type) := match fn_name
            case "convertClass"     then (parseConvertClass,     CONVERT_CLASS_TYPE);
            case "convertClassIf"   then (parseConvertClassIf,   CONVERT_CLASS_IF_TYPE);
            case "convertElement"   then (parseConvertElement,   CONVERT_ELEMENT_TYPE);
            case "convertModifiers" then (parseConvertModifiers, CONVERT_MODIFIER_TYPE);
            case "convertMessage"   then (parseConvertMessage,   CONVERT_MESSAGE_TYPE);
            else
              algorithm
                printConversionRuleError(stmt);
              then
                fail();
          end match;

          args := list(expandArg(a) for a in args);
          args := list(concatStringExps(a) for a in args);

          for a in vectorizeArgs(args, fn_type, stmt) loop
            rules := parse_fn(a, stmt.info, rules);
          end for;
        then
          ();

      else
        algorithm
          printConversionRuleError(stmt);
        then
          fail();

    end match;
  end parseRule;

  function expandArg
    "Converts fill(0, _) into {}."
    input Absyn.Exp exp;
    output Absyn.Exp outExp;
  algorithm
    outExp := match exp
      case Absyn.Exp.CALL(function_ = Absyn.ComponentRef.CREF_IDENT(name = "fill"),
                          functionArgs = Absyn.FunctionArgs.FUNCTIONARGS(args =
                            {_, Absyn.Exp.INTEGER(value = 0)}))
        then Absyn.Exp.ARRAY({});

      else exp;
    end match;
  end expandArg;

  function concatStringExps
    "Concatenates \"str1\" + \"str2\" expressions into \"str1str2\"."
    input Absyn.Exp exp;
    output Absyn.Exp outExp;
  protected
    String str1, str2;
  algorithm
    outExp := match exp
      case Absyn.Exp.BINARY(op = Absyn.Operator.ADD())
        algorithm
          Absyn.Exp.STRING(value = str1) := concatStringExps(exp.exp1);
          Absyn.Exp.STRING(value = str2) := concatStringExps(exp.exp2);
        then
          Absyn.Exp.STRING(str1 + str2);

      case Absyn.Exp.ARRAY()
        then Absyn.Exp.ARRAY(list(concatStringExps(e) for e in exp.arrayExp));

      else exp;
    end match;
  end concatStringExps;

  function vectorizeArgs
    "Vectorizes a list of function arguments using the vectorization rules."
    input list<Absyn.Exp> args;
    input list<ArgType> fnType;
    input GlobalScript.Statement stmt;
    output list<list<Absyn.Exp>> vargs;
  protected
    Integer vdim = -1, dim;
    list<ArgType> fn_ty = fnType;
    ArgType arg_ty;
    list<Boolean> is_varg = {};
    list<Absyn.Exp> expl;
  algorithm
    if listLength(args) > listLength(fnType) then
      printConversionRuleError(stmt);
    end if;

    // Get the dimension to vectorize along, if any.
    for arg in args loop
      arg_ty :: fn_ty := fn_ty;

      (vdim, is_varg) := match (arg, arg_ty)
        // Got array, expected scalar => vectorize.
        case (Absyn.Exp.ARRAY(), ArgType.SCALAR)
          algorithm
            dim := listLength(arg.arrayExp);

            if vdim >= 0 and dim <> vdim then
              printConversionRuleError(stmt);
            end if;
          then
            (dim, true :: is_varg);

        // Got array, expected array => do nothing.
        case (Absyn.Exp.ARRAY(), ArgType.ARRAY)
          then (vdim, false :: is_varg);

        // Got scalar, expected array => error.
        case (_, ArgType.ARRAY)
          algorithm
            printConversionRuleError(stmt);
          then
            fail();

        // Got scalar, expected scalar => do nothing.
        else (vdim, false :: is_varg);
      end match;
    end for;

    if vdim == 0 then
      // Empty array arguments => ignore call
      vargs := {};
    elseif vdim == -1 then
      // No array arguments => scalar call
      vargs := {args};
    else
      // Array arguments => vectorize call
      vargs := {};

      for arg in listReverse(args) loop
        if listHead(is_varg) then
          Absyn.Exp.ARRAY(arrayExp = expl) := arg;
          vargs := expl :: vargs;
        else
          vargs := List.fill(arg, vdim) :: vargs;
        end if;

        is_varg := listRest(is_varg);
      end for;

      vargs := List.transposeList(vargs);
    end if;
  end vectorizeArgs;

  function statementInfo
    "Returns the SourceInfo contained in a statement."
    input GlobalScript.Statement stmt;
    output SourceInfo info;
  algorithm
    info := match stmt
      case GlobalScript.Statement.IEXP() then stmt.info;
      else Absyn.dummyInfo;
    end match;
  end statementInfo;

  function printConversionRuleError
    "Prints a generic error for invalid conversion rules and fails."
    input GlobalScript.Statement stmt;
  algorithm
    Error.addSourceMessage(Error.INVALID_CONVERSION_RULE,
      {GlobalScriptDump.printIstmtStr(stmt)}, statementInfo(stmt));
    fail();
  end printConversionRuleError;

  function parseConvertClass
    "Converts a convertClass statement into a conversion rule and inserts it
     into the conversion rules structure."
    input list<Absyn.Exp> args;
    input SourceInfo info;
    input output ConversionRules rules;
  algorithm
    () := match args
      local
        String old_cls, new_cls;

      case {Absyn.Exp.STRING(value = old_cls), Absyn.Exp.STRING(value = new_cls)}
        algorithm
          parseConvertClassStr(old_cls, new_cls, rules);
        then
          ();

      else
        algorithm
          Error.addSourceMessage(Error.INVALID_CONVERSION_RULE,
            {List.toStringCustom(args, Dump.printExpStr, "convertClass", "(", ", ", ")", true)}, info);
        then
          fail();

    end match;
  end parseConvertClass;

  function parseConvertClassStr
    input String oldName;
    input String newName;
    input output ConversionRules rules;
  protected
    list<String> old_path;
    ConversionRule rule;
  algorithm
    old_path := parsePathList(oldName);
    rule := ConversionRule.CLASS(parsePathList(newName));
    rules := addRule(old_path, rule, rules);
  end parseConvertClassStr;

  function parseConvertClassIf
    "Converts a conertClassIf statement into a conversion rule and inserts it
     into the conversion rules structure."
    input list<Absyn.Exp> args;
    input SourceInfo info;
    input output ConversionRules rules;
  algorithm
    Error.terminate(getInstanceName() + ": not implemented", info);
  end parseConvertClassIf;

  function parseConvertElement
    "Converts a convertElement statement into a conversion rule and inserts it
     into the conversion rules structure."
    input list<Absyn.Exp> args;
    input SourceInfo info;
    input output ConversionRules rules;
  algorithm
    () := match args
      local
        String cls_name, old_name, new_name;
        ConversionRule rule;

      // Invalid but previously used form, see the note in the specification.
      case {Absyn.Exp.STRING(value = cls_name),
            Absyn.Exp.STRING(value = old_name),
            Absyn.Exp.STRING(value = "")}
        algorithm
          rule := ConversionRule.MODIFIERS({Parser.stringMod(old_name)}, {}, false, info);
          rules := addRule(parsePathList(cls_name), rule, rules);
        then
          ();

      case {Absyn.Exp.STRING(value = cls_name),
            Absyn.Exp.STRING(value = old_name),
            Absyn.Exp.STRING(value = new_name)}
        algorithm
          rule := ConversionRule.ELEMENT(old_name, parsePathList(new_name));
          rules := addRule(parsePathList(cls_name), rule, rules);
        then
          ();

      else
        algorithm
          Error.addSourceMessage(Error.INVALID_CONVERSION_RULE,
            {List.toStringCustom(args, Dump.printExpStr, "convertElement", "(", ", ", ")", true)}, info);
        then
          fail();

    end match;
  end parseConvertElement;

  function parseConvertModifiers
    "Converts a convertModifiers statement into a conversion rule and inserts it
     into the conversion rules structure."
    input list<Absyn.Exp> args;
    input SourceInfo info;
    input output ConversionRules rules;
  algorithm
    rules := matchcontinue args
      local
        String cls_name;
        list<Absyn.Exp> old_mods, new_mods;
        Boolean simplify;

      case {Absyn.Exp.STRING(value = cls_name),
            Absyn.Exp.ARRAY(arrayExp = old_mods),
            Absyn.Exp.ARRAY(arrayExp = new_mods)}
        then parseConvertModifiers2(cls_name, old_mods, new_mods, false, info, rules);

      case {Absyn.Exp.STRING(value = cls_name),
            Absyn.Exp.ARRAY(arrayExp = old_mods),
            Absyn.Exp.ARRAY(arrayExp = new_mods),
            Absyn.Exp.BOOL(value = simplify)}
        then parseConvertModifiers2(cls_name, old_mods, new_mods, simplify, info, rules);

      else
        algorithm
          Error.addSourceMessage(Error.INVALID_CONVERSION_RULE,
            {List.toStringCustom(args, Dump.printExpStr, "convertModifiers", "(", ", ", ")", true)}, info);
        then
          fail();

    end matchcontinue;
  end parseConvertModifiers;

  function parseConvertModifiers2
    input String className;
    input list<Absyn.Exp> oldMods;
    input list<Absyn.Exp> newMods;
    input Boolean simplify;
    input SourceInfo info;
    input output ConversionRules rules;
  protected
    list<String> cls_path;
    list<Absyn.ElementArg> old_mods, new_mods;
  algorithm
    cls_path := parsePathList(className);
    old_mods := list(parseModifier(m, info) for m in oldMods);
    new_mods := list(parseModifier(m, info) for m in newMods);
    rules := addRule(cls_path, ConversionRule.MODIFIERS(old_mods, new_mods, simplify, info), rules);
  end parseConvertModifiers2;

  function parseModifier
    "Parses a string expression into an Absyn modifier. Fails if the given
     expressions isn't a string or not a syntactically valid modifier."
    input Absyn.Exp mod;
    input SourceInfo info;
    output Absyn.ElementArg outMod;
  protected
    String str;
  algorithm
    Absyn.Exp.STRING(value = str) := mod;
    str := System.unescapedString(str);
    str := quotePlaceholders(str, info);
    outMod := Parser.stringMod(str);
  end parseModifier;

  function quotePlaceholders
    "Quotes placeholder names in conversion modifiers, i.e. %name% => '%name%',
     so they can be parsed by the normal Modelica parser."
    input output String str;
    input SourceInfo info;
  protected
    list<String> strl, res = {};
    Boolean in_ident = false;
  algorithm
    strl := System.strtokIncludingDelimiters(str, "%");

    if listLength(strl) <= 1 then
      return;
    end if;

    for s in strl loop
      if s == "%" then
        s := if in_ident then "%'" else "'%";
        in_ident := not in_ident;
      end if;

      res := s :: res;
    end for;

    if in_ident then
      Error.addSourceMessage(Error.CONVERSION_MISMATCHED_PLACEHOLDER, {str}, info);
      fail();
    end if;

    str := stringAppendList(listReverseInPlace(res));
  end quotePlaceholders;

  function parseConvertMessage
    "Converts a convertMessage statement into a conversion rule and inserts it
     into the conversion rules structure."
    input list<Absyn.Exp> args;
    input SourceInfo info;
    input output ConversionRules rules;
  algorithm
    () := match args
      local
        String cls_name, msg, old_element;
        ConversionRule rule;

      case {Absyn.Exp.STRING(value = cls_name), Absyn.Exp.STRING(value = msg)}
        algorithm
          rule := ConversionRule.MESSAGE(msg, NONE());
          rules := addRule(parsePathList(cls_name), rule, rules);
        then
          ();

      case {Absyn.Exp.STRING(value = cls_name), Absyn.Exp.STRING(value = msg), Absyn.Exp.STRING(value = old_element)}
        algorithm
          rule := ConversionRule.MESSAGE(msg, SOME(old_element));
          rules := addRule(parsePathList(cls_name), rule, rules);
        then
          ();

      else
        algorithm
          Error.addSourceMessage(Error.INVALID_CONVERSION_RULE,
            {List.toStringCustom(args, Dump.printExpStr, "convertMessage", "(", ", ", ")", true)}, info);
        then
          fail();

    end match;
  end parseConvertMessage;

  function parsePathList
    "Splits a string into a list of strings using . as delimiter."
    input String str;
    output list<String> path = Util.stringSplitAtChar(str, ".");
  end parsePathList;

  function addRule
    "Inserts a rule into the conversion rules structure using the given path."
    input list<String> path;
    input ConversionRule rule;
    input output ConversionRules rules;
  algorithm
    updateNode(SOME(rules), path, rule, 0);
  end addRule;

  function updateNode
    "Adds the given rule to an existing node in the conversion rules structure,
     or to a new node if there's no existing node."
    input Option<ConversionRules> onode;
    input list<String> path;
    input ConversionRule rule;
    input Integer depth;
    output ConversionRules node;
  algorithm
    if isSome(onode) then
      SOME(node) := onode;
    else
      node := ConversionRules.newNode(depth);
    end if;

    if listEmpty(path) then
      node := addNodeRule(rule, node);
    else
      UnorderedMap.addUpdate(listHead(path),
        function updateNode(path = listRest(path), rule = rule, depth = depth + 1), node.nodes);
    end if;
  end updateNode;

  function addNodeRule
    "Adds a rule to the node for the class that the rule is for."
    input ConversionRule rule;
    input output ConversionRules node;
  algorithm
    () := match rule
      local
        String name;

      case ConversionRule.ELEMENT()
        algorithm
          addElementRule(rule.oldName, rule, node.elements);
        then
          ();

      case ConversionRule.MESSAGE(oldElement = SOME(name))
        algorithm
          addElementRule(name, rule, node.elements);
        then
          ();

      case ConversionRule.MODIFIERS()
        algorithm
          node.modifiers := rule :: node.modifiers;
        then
          ();

      // convertClass is considered before convertMessage for the same class.
      case ConversionRule.MESSAGE()
        algorithm
          node.classRule := if isSome(node.classRule) then node.classRule else SOME(rule);
        then
          ();

      else
        algorithm
          node.classRule := SOME(rule);
        then
          ();
    end match;
  end addNodeRule;

  function addElementRule
    input String name;
    input ConversionRule rule;
    input RuleTable elements;
  protected
    String prefix = "";
  algorithm
    for n in parsePathList(name) loop
      prefix := if stringEmpty(prefix) then n else prefix + "." + n;

      if not UnorderedMap.contains(prefix, elements) then
        UnorderedMap.add(prefix, NONE(), elements);
      end if;
    end for;

    UnorderedMap.add(name, SOME(rule), elements);
  end addElementRule;

  function lookupRuleNode
    "Looks up a node in the conversion rules structure."
    input list<String> path;
    input ConversionRules rules;
    output Option<ConversionRules> outNode = SOME(rules);
  protected
    ConversionRules node = rules;
  algorithm
    for name in path loop
      outNode := UnorderedMap.get(name, node.nodes);

      if isNone(outNode) then
        return;
      end if;

      SOME(node) := outNode;
    end for;
  end lookupRuleNode;

  function hasRules
    "Returns whether there are any rules for a class or an element, or for
     something in it, given its full name."
    input list<String> path;
    input ConversionRules rules;
    output Boolean res = false;
  protected
    ConversionRules node = rules;
    Option<ConversionRules> onode;
    list<String> rest = path;
  algorithm
    while not listEmpty(rest) loop
      if not UnorderedMap.isEmpty(node.elements) and
         UnorderedMap.contains(stringDelimitList(rest, "."), node.elements) then
        res := true;
        return;
      end if;

      onode := UnorderedMap.get(listHead(rest), node.nodes);

      if isNone(onode) then
        return;
      end if;

      SOME(node) := onode;
      rest := listRest(rest);
    end while;

    res := true;
  end hasRules;

  function lookupElementRule
    "Returns the rule for the longest prefix of an element name, and the number
     of names in the prefix."
    input list<String> names;
    input RuleTable elements;
    output Option<ConversionRule> rule = NONE();
    output Integer len = 0;
  protected
    String prefix = "";
    Integer n = 0;
    Option<OptRule> entry;
    Option<ConversionRule> found;
  algorithm
    for name in names loop
      prefix := if n == 0 then name else prefix + "." + name;
      n := n + 1;
      entry := UnorderedMap.get(prefix, elements);

      if isNone(entry) then
        return;
      end if;

      SOME(found) := entry;

      if isSome(found) then
        rule := found;
        len := n;
      end if;
    end for;
  end lookupElementRule;

  function applyRules
    "Applies the rules to the full name of something in a library. The longest
     class paths are used first: the convertElement rules for each class, and
     then convertClass or convertMessage for the longest path that has one."
    input list<String> path;
    input ConversionRules rules;
    output list<String> newPath = path;
    output Option<String> message = NONE();
  protected
    list<ConversionRules> nodes = {};
    ConversionRules node = rules;
    Option<ConversionRules> onode;
    Option<ConversionRule> rule;
    Integer len, last = listLength(path);
    Boolean found = false;
  algorithm
    for name in path loop
      onode := UnorderedMap.get(name, node.nodes);

      if isNone(onode) then
        break;
      end if;

      SOME(node) := onode;
      nodes := node :: nodes;
    end for;

    for n in nodes loop
      (rule, len) := lookupElementRule(List.stripN(path, n.depth), n.elements);

      if isSome(rule) and n.depth + len <= last then
        () := match rule
          local
            list<String> new_name;
            String str;

          case SOME(ConversionRule.ELEMENT(newName = new_name))
            algorithm
              newPath := listAppend(List.firstN(newPath, n.depth),
                listAppend(new_name, List.stripN(newPath, n.depth + len)));
              last := n.depth;
            then
              ();

          case SOME(ConversionRule.MESSAGE(message = str))
            algorithm
              message := SOME(str);
            then
              ();

          else ();
        end match;
      end if;

      found := match n.classRule
        local
          list<String> new_class;
          String str;

        case SOME(ConversionRule.CLASS(newPath = new_class))
          algorithm
            newPath := listAppend(new_class, List.stripN(newPath, n.depth));
          then
            true;

        case SOME(ConversionRule.MESSAGE(message = str))
          algorithm
            message := SOME(str);
          then
            true;

        else false;
      end match;

      if found then
        return;
      end if;
    end for;
  end applyRules;

  function newScope
    input String name;
    input String fullName;
    input list<Absyn.Path> baseClasses;
    input Boolean isClassExtends;
    input Boolean isEncapsulated;
    output Scope scope;
  algorithm
    scope := Scope.SCOPE(name, fullName,
      UnorderedMap.new<Scope>(stringHashDjb2, stringEq),
      UnorderedMap.new<Absyn.Path>(stringHashDjb2, stringEq),
      UnorderedSet.new<String>(stringHashDjb2, stringEq),
      UnorderedMap.new<ImportData>(stringHashDjb2, stringEq),
      {}, baseClasses, isClassExtends, isEncapsulated);
  end newScope;

  function newClassScope
    input Absyn.Class cls;
    input String parent;
    output Scope scope;
  protected
    String name = AbsynUtil.className(cls);
    list<Absyn.Path> base_classes;
    Boolean is_class_extends, is_encapsulated;
  algorithm
    (base_classes, is_class_extends, is_encapsulated) := match cls
      local
        Absyn.TypeSpec ty;

      case Absyn.Class.CLASS(body = Absyn.ClassDef.DERIVED(typeSpec = ty))
        then ({AbsynUtil.typeSpecPath(ty)}, false, cls.encapsulatedPrefix);
      case Absyn.Class.CLASS(body = Absyn.ClassDef.CLASS_EXTENDS()) then ({}, true, cls.encapsulatedPrefix);
      case Absyn.Class.CLASS() then ({}, false, cls.encapsulatedPrefix);
    end match;

    scope := newScope(name, if stringEmpty(parent) then name else parent + "." + name,
      base_classes, is_class_extends, is_encapsulated);

    for element in AbsynUtil.getElementItemsInClass(cls) loop
      scope := addElementToScope(element, scope);
    end for;
  end newClassScope;

  function addElementToScope
    input Absyn.ElementItem element;
    input output Scope scope;
  algorithm
    () := match element
      local
        Absyn.Element elem;

      case Absyn.ElementItem.ELEMENTITEM(element = elem as Absyn.Element.ELEMENT())
        algorithm
          scope := addElementSpecToScope(elem.specification, isRedeclare(elem.redeclareKeywords), scope);
        then
          ();

      else ();
    end match;
  end addElementToScope;

  function addElementSpecToScope
    input Absyn.ElementSpec spec;
    input Boolean isRedeclared;
    input output Scope scope;
  protected
    String name;
  algorithm
    () := match spec
      case Absyn.ElementSpec.CLASSDEF()
        algorithm
          name := AbsynUtil.className(spec.class_);
          UnorderedMap.add(name, newClassScope(spec.class_, scope.fullName), scope.classes);

          if isRedeclared then
            UnorderedSet.add(name, scope.redeclared);
          end if;
        then
          ();

      case Absyn.ElementSpec.COMPONENTS()
        algorithm
          for c in spec.components loop
            name := AbsynUtil.componentName(c);
            UnorderedMap.add(name, AbsynUtil.typeSpecPath(spec.typeSpec), scope.components);

            if isRedeclared then
              UnorderedSet.add(name, scope.redeclared);
            end if;
          end for;
        then
          ();

      case Absyn.ElementSpec.EXTENDS()
        algorithm
          scope.baseClasses := spec.path :: scope.baseClasses;
        then
          ();

      case Absyn.ElementSpec.IMPORT()
        algorithm
          scope := addImport(spec.import_, scope);
        then
          ();

      else ();
    end match;
  end addElementSpecToScope;

  function isRedeclare
    input Option<Absyn.RedeclareKeywords> keywords;
    output Boolean res;
  algorithm
    res := match keywords
      case SOME(Absyn.RedeclareKeywords.REDECLARE()) then true;
      case SOME(Absyn.RedeclareKeywords.REDECLARE_REPLACEABLE()) then true;
      else false;
    end match;
  end isRedeclare;

  function addImport
    input Absyn.Import imp;
    input output Scope scope;
  algorithm
    () := match imp
      case Absyn.Import.NAMED_IMPORT()
        algorithm
          UnorderedMap.add(imp.name, ImportData.IMPORT_DATA(imp.path, true), scope.imports);
        then
          ();

      case Absyn.Import.QUAL_IMPORT()
        algorithm
          UnorderedMap.add(AbsynUtil.pathLastIdent(imp.path), ImportData.IMPORT_DATA(imp.path, false), scope.imports);
        then
          ();

      case Absyn.Import.UNQUAL_IMPORT()
        algorithm
          scope.unqualifiedImports := imp.path :: scope.unqualifiedImports;
        then
          ();

      case Absyn.Import.GROUP_IMPORT()
        algorithm
          for group in imp.groups loop
            addGroupImport(imp.prefix, group, scope.imports);
          end for;
        then
          ();

      else ();
    end match;
  end addImport;

  function addGroupImport
    input Absyn.Path prefix;
    input Absyn.GroupImport imp;
    input UnorderedMap<String, ImportData> imports;
  algorithm
    () := match imp
      case Absyn.GroupImport.GROUP_IMPORT_NAME()
        algorithm
          UnorderedMap.add(imp.name, ImportData.IMPORT_DATA(AbsynUtil.suffixPath(prefix, imp.name), false), imports);
        then
          ();

      case Absyn.GroupImport.GROUP_IMPORT_RENAME()
        algorithm
          UnorderedMap.add(imp.rename, ImportData.IMPORT_DATA(AbsynUtil.suffixPath(prefix, imp.name), true), imports);
        then
          ();
    end match;
  end addGroupImport;

  function newEnv
    "Creates an environment that only contains the given class."
    input Absyn.Class cls;
    output Env env;
  protected
    Scope scope = newScope("", "", {}, false, false);
  algorithm
    UnorderedMap.add(AbsynUtil.className(cls), newClassScope(cls, ""), scope.classes);
    env := Env.ENV({scope}, newNameTable(), Cache.CACHE(
      UnorderedMap.new<OptNameInfoList>(stringHashDjb2, stringEq),
      UnorderedMap.new<NameTable>(stringHashDjb2, stringEq),
      UnorderedMap.new<NamesList>(stringHashDjb2, stringEq)));
  end newEnv;

  function newNameTable
    output NameTable table = UnorderedMap.new<NameInfo>(stringHashDjb2, stringEq);
  end newNameTable;

  function classEnv
    "Returns the environment to convert a declared class in."
    input Absyn.Class cls;
    input Env env;
    output Env outEnv;
  protected
    Scope scope = listHead(env.scopes);
  algorithm
    outEnv := match cls
      // A short class definition is not a scope for its modifiers.
      case Absyn.Class.CLASS(body = Absyn.ClassDef.DERIVED())
        then if cls.encapsulatedPrefix then globalEnv(env) else env;
      case Absyn.Class.CLASS() guard UnorderedMap.contains(cls.name, scope.classes)
        then Env.ENV(UnorderedMap.getOrFail(cls.name, scope.classes) :: env.scopes, newNameTable(), env.cache);
      else env;
    end match;
  end classEnv;

  function globalEnv
    input output Env env;
  algorithm
    env := Env.ENV({List.last(env.scopes)}, newNameTable(), env.cache);
  end globalEnv;

  function iteratorEnv
    "Adds a scope that contains an iterator to the environment."
    input String name;
    input output Env env;
  protected
    Scope scope = newScope("", "", {}, false, false);
  algorithm
    UnorderedMap.add(name, Absyn.Path.IDENT("Integer"), scope.components);
    env := Env.ENV(scope :: env.scopes, newNameTable(), env.cache);
  end iteratorEnv;

  function isUnknown
    input NameInfo info;
    output Boolean res;
  algorithm
    res := match info
      case NameInfo.UNKNOWN_NAME() then true;
      else false;
    end match;
  end isUnknown;

  function localName
    "Returns the new name of something in the package to convert."
    input NameInfo info;
    output Option<String> name;
  algorithm
    name := match info
      case NameInfo.LOCAL_CLASS() then SOME(info.name);
      case NameInfo.LOCAL_COMPONENT() then SOME(info.name);
      else NONE();
    end match;
  end localName;

  function isComponent
    input NameInfo info;
    output Boolean res;
  algorithm
    res := match info
      case NameInfo.LOCAL_COMPONENT() then true;
      else false;
    end match;
  end isComponent;

  function stripPrefix
    "Returns the rest of a name that starts with the given prefix."
    input list<String> prefix;
    input list<String> name;
    output Option<list<String>> outRest = NONE();
  protected
    list<String> rest = name;
  algorithm
    for p in prefix loop
      if listEmpty(rest) then
        return;
      elseif listHead(rest) <> p then
        return;
      end if;

      rest := listRest(rest);
    end for;

    outRest := SOME(rest);
  end stripPrefix;

  function lookupEnvName
    "Looks up the first name of a path in the environment. It's assumed to be
     from a library if it's not found."
    input String name;
    input ConversionRules rules;
    input Env env;
    output NameInfo info;
  protected
    Option<NameInfo> cached = UnorderedMap.get(name, env.names);
  algorithm
    if isSome(cached) then
      info := Util.getOption(cached);
    else
      info := lookupName(name, env.scopes, false, rules, env.cache);
      UnorderedMap.add(name, info, env.names);
    end if;
  end lookupEnvName;

  function lookupPath
    "Looks up a path in the given scopes."
    input Absyn.Path path;
    input list<Scope> scopes;
    input Boolean isBaseClass;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info;
  algorithm
    info := match path
      local
        String name;
        list<String> rest;

      case Absyn.Path.FULLYQUALIFIED()
        then lookupPath(path.path, {List.last(scopes)}, false, rules, cache);

      else
        algorithm
          name :: rest := AbsynUtil.pathToStringList(path);
          info := lookupName(name, scopes, isBaseClass, rules, cache);
        then
          lookupElements(rest, info, rules, cache);
    end match;
  end lookupPath;

  function lookupElements
    "Looks up the rest of a path, given what the first part of it refers to."
    input list<String> names;
    input output NameInfo info;
    input ConversionRules rules;
    input Cache cache;
  algorithm
    info := match (names, info)
      local
        String name;
        list<String> rest;

      case ({}, _) then info;
      case (_, NameInfo.LIBRARY_NAME())
        then NameInfo.LIBRARY_NAME(listAppend(info.path, names), info.base, info.prefix);
      case (name :: rest, _)
        then lookupElements(rest, lookupElement(name, info, rules, cache), rules, cache);
    end match;
  end lookupElements;

  function lookupName
    "Looks up a name in each of the given scopes until it's found. The name of a
     base class of the first scope can't be inherited."
    input String name;
    input list<Scope> scopes;
    input Boolean isBaseClass;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info = NameInfo.UNKNOWN_NAME();
  protected
    list<Scope> rest_scopes = scopes;
    Scope scope;
    Boolean is_base_class = isBaseClass;
  algorithm
    while isUnknown(info) and not listEmpty(rest_scopes) loop
      scope := listHead(rest_scopes);
      info := if is_base_class then lookupDeclared(name, rest_scopes, rules, cache)
              else lookupMember(name, rest_scopes, rules, cache);
      is_base_class := false;

      if isUnknown(info) then
        info := lookupImport(name, rest_scopes, rules, cache);

        if not isUnknown(info) then
          info := checkImportHidden(name, info, scopes, listLength(rest_scopes), rules, cache);
        end if;
      end if;

      rest_scopes := if scope.isEncapsulated then {} else listRest(rest_scopes);
    end while;

    if isUnknown(info) then
      info := NameInfo.LIBRARY_NAME({name}, NONE(), {});
    end if;
  end lookupName;

  function lookupElement
    "Looks up an element in a class, or in the type of a component. Elements in
     library classes are only found if there are any rules for them."
    input String name;
    input NameInfo cls;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info;
  algorithm
    info := match cls
      local
        list<String> path;

      case NameInfo.LOCAL_CLASS() then lookupMember(name, cls.scopes, rules, cache);
      case NameInfo.LOCAL_COMPONENT()
        then lookupElement(name, lookupPath(cls.ty, cls.scopes, false, rules, cache), rules, cache);

      case NameInfo.LIBRARY_NAME()
        algorithm
          path := List.appendElt(name, cls.path);
        then
          if hasRules(path, rules) then NameInfo.LIBRARY_NAME(path, SOME(applyRules(cls.path, rules)), {})
          else NameInfo.UNKNOWN_NAME();

      else NameInfo.UNKNOWN_NAME();
    end match;
  end lookupElement;

  function lookupMember
    "Looks up a declared or inherited name in the first of the given scopes."
    input String name;
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info = lookupDeclared(name, scopes, rules, cache);
  algorithm
    if isUnknown(info) then
      info := lookupInherited(name, scopes, rules, cache);
    end if;
  end lookupMember;

  function lookupDeclared
    "Looks up a name declared in the first of the given scopes."
    input String name;
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info = NameInfo.UNKNOWN_NAME();
  protected
    Scope scope = listHead(scopes);
    Option<Scope> cls = UnorderedMap.get(name, scope.classes);
    Option<Absyn.Path> ty = UnorderedMap.get(name, scope.components);
  algorithm
    if isSome(cls) then
      info := NameInfo.LOCAL_CLASS(declaredName(name, scopes, rules, cache), Util.getOption(cls) :: scopes);
    elseif isSome(ty) then
      info := NameInfo.LOCAL_COMPONENT(declaredName(name, scopes, rules, cache), Util.getOption(ty), scopes);
    end if;
  end lookupDeclared;

  function declaredName
    "Returns the new name of an element declared in the first of the given scopes,
     which is only renamed if it redeclares an element that is."
    input output String name;
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
  protected
    Scope scope = listHead(scopes);
  algorithm
    if UnorderedSet.contains(name, scope.redeclared) then
      name := convertElementName(name, lookupInherited(name, scopes, rules, cache), rules, cache);
    end if;
  end declaredName;

  function lookupInherited
    "Looks up a name in the base classes of the first of the given scopes."
    input String name;
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info = NameInfo.UNKNOWN_NAME();
  protected
    Scope scope = listHead(scopes);
    Option<NameInfoList> bases;
    Option<NameTable> otable;
    NameTable table;
    Option<NameInfo> cached;
  algorithm
    if listEmpty(scope.baseClasses) and not scope.isClassExtends then
      return;
    end if;

    bases := lookupBaseClasses(scopes, rules, cache);

    if isNone(bases) then
      return;
    end if;

    otable := UnorderedMap.get(scope.fullName, cache.inherited);
    table := if isSome(otable) then Util.getOption(otable) else newNameTable();

    if isNone(otable) then
      UnorderedMap.add(scope.fullName, table, cache.inherited);
    end if;

    cached := UnorderedMap.get(name, table);

    if isSome(cached) then
      info := Util.getOption(cached);
      return;
    end if;

    // Added before the lookup to stop recursive inheritance.
    UnorderedMap.add(name, info, table);

    for base in Util.getOption(bases) loop
      info := lookupElement(name, base, rules, cache);

      if not isUnknown(info) then
        break;
      end if;
    end for;

    UnorderedMap.add(name, info, table);
  end lookupInherited;

  function lookupBaseClasses
    "Looks up the base classes of the first of the given scopes. Returns NONE() if
     they are already being looked up, i.e. for recursive inheritance."
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
    output Option<NameInfoList> classes;
  protected
    Scope scope = listHead(scopes);
    Option<OptNameInfoList> cached = UnorderedMap.get(scope.fullName, cache.baseClasses);
  algorithm
    if isSome(cached) then
      SOME(classes) := cached;
      return;
    end if;

    UnorderedMap.add(scope.fullName, NONE(), cache.baseClasses);

    if scope.isClassExtends then
      classes := SOME({lookupInherited(scope.name, listRest(scopes), rules, cache)});
    else
      classes := SOME(list(lookupPath(b, scopes, true, rules, cache) for b in scope.baseClasses));
    end if;

    UnorderedMap.add(scope.fullName, classes, cache.baseClasses);
  end lookupBaseClasses;

  function hasModifierRules
    input list<String> path;
    input ConversionRules rules;
    output Boolean res;
  protected
    Option<ConversionRules> node = lookupRuleNode(path, rules);
  algorithm
    res := match node
      local
        ConversionRules n;

      case SOME(n) then not listEmpty(n.modifiers);
      else false;
    end match;
  end hasModifierRules;

  function lookupLibraryClasses
    "Returns the names of the library classes with convertModifiers rules that a
     class is derived from."
    input NameInfo cls;
    input ConversionRules rules;
    input Cache cache;
    output list<list<String>> classes;
  algorithm
    classes := match cls
      local
        Scope scope;
        Option<NamesList> cached;
        Option<NameInfoList> bases;
        UnorderedMap<String, Names> res;

      case NameInfo.LIBRARY_NAME() then if hasModifierRules(cls.path, rules) then {cls.path} else {};
      case NameInfo.LOCAL_COMPONENT()
        then lookupLibraryClasses(lookupPath(cls.ty, cls.scopes, false, rules, cache), rules, cache);

      case NameInfo.LOCAL_CLASS(scopes = scope :: _)
        algorithm
          cached := UnorderedMap.get(scope.fullName, cache.libraryClasses);

          if isSome(cached) then
            classes := Util.getOption(cached);
          else
            UnorderedMap.add(scope.fullName, {}, cache.libraryClasses);
            bases := lookupBaseClasses(cls.scopes, rules, cache);
            res := UnorderedMap.new<Names>(stringHashDjb2, stringEq);

            for base in Util.getOptionOrDefault(bases, {}) loop
              for c in lookupLibraryClasses(base, rules, cache) loop
                UnorderedMap.add(stringDelimitList(c, "."), c, res);
              end for;
            end for;

            classes := UnorderedMap.valueList(res);
            UnorderedMap.add(scope.fullName, classes, cache.libraryClasses);
          end if;
        then
          classes;

      else {};
    end match;
  end lookupLibraryClasses;

  function lookupImport
    "Looks up an imported name in the first of the given scopes."
    input String name;
    input list<Scope> scopes;
    input ConversionRules rules;
    input Cache cache;
    output NameInfo info = NameInfo.UNKNOWN_NAME();
  protected
    Scope scope = listHead(scopes);
    list<Scope> global_scope = {List.last(scopes)};
    Option<ImportData> oimp = UnorderedMap.get(name, scope.imports);
    ImportData imp;
    list<String> new_path;
  algorithm
    if isSome(oimp) then
      SOME(imp) := oimp;
      info := lookupPath(imp.path, global_scope, false, rules, cache);
      info := match info
        case NameInfo.LIBRARY_NAME()
          algorithm
            new_path := applyRules(info.path, rules);
          then
            NameInfo.LIBRARY_NAME(info.path, SOME(new_path), {if imp.renamed then name else List.last(new_path)});
        case NameInfo.LOCAL_CLASS() then NameInfo.LOCAL_CLASS(name, info.scopes);
        case NameInfo.LOCAL_COMPONENT() then NameInfo.LOCAL_COMPONENT(name, info.ty, info.scopes);
        else info;
      end match;
      return;
    end if;

    for path in scope.unqualifiedImports loop
      info := lookupElement(name, lookupPath(path, global_scope, false, rules, cache), rules, cache);

      if not isUnknown(info) then
        return;
      end if;
    end for;
  end lookupImport;

  function checkImportHidden
    "The new name of something that is imported might be hidden by a name declared
     in the scope of the import or in a scope inside it, in that case the full
     name must be used instead."
    input String name;
    input output NameInfo info;
    input list<Scope> scopes;
    input Integer importScope;
    input ConversionRules rules;
    input Cache cache;
  protected
    String new_name;
    list<Scope> rest_scopes = scopes;
  algorithm
    new_name := match info
      case NameInfo.LIBRARY_NAME() then listHead(convertNames({name}, info, false, rules, cache));
      else name;
    end match;

    if new_name == name then
      return;
    end if;

    for i in listLength(scopes):-1:importScope loop
      if not isUnknown(lookupMember(new_name, rest_scopes, rules, cache)) then
        info := match info
          case NameInfo.LIBRARY_NAME() then NameInfo.LIBRARY_NAME(info.path, NONE(), {});
          else info;
        end match;
        return;
      end if;

      rest_scopes := listRest(rest_scopes);
    end for;
  end checkImportHidden;

  function convertNames
    "Converts a name, given what the first part of it refers to."
    input list<String> names;
    input NameInfo first;
    input Boolean isElement "True if the name is looked up in the type of an element";
    input ConversionRules rules;
    input Cache cache;
    output list<String> newNames;
    output NameInfo info = first "What the whole name refers to, the prefix is what comes before the base";
    output Option<String> message = NONE();
    output Option<list<String>> movedPath = NONE() "The new full name of an element that is moved to another element";
  protected
    list<String> rest = names, prefix = {}, new_path;
    Option<String> name = localName(first);
    Option<list<String>> stripped;
    Boolean is_element = isElement;
  algorithm
    while isSome(name) and not listEmpty(rest) loop
      is_element := is_element or isComponent(info);
      prefix := Util.getOption(name) :: prefix;
      rest := listRest(rest);

      if not listEmpty(rest) then
        info := lookupElement(listHead(rest), info, rules, cache);
        name := localName(info);
      end if;
    end while;

    newNames := List.append_reverse(prefix, rest);

    if listEmpty(rest) then
      return;
    end if;

    () := match info
      local
        list<String> path, info_prefix;
        Option<list<String>> base;

      case NameInfo.LIBRARY_NAME(base = base)
        algorithm
          path := listAppend(info.path, listRest(rest));
          info_prefix := List.append_reverse(prefix, info.prefix);
          info := NameInfo.LIBRARY_NAME(path, base, info_prefix);
          (new_path, message) := applyRules(path, rules);

          if not List.isEqualOnTrue(new_path, path, stringEq) then
            stripped := if isSome(base) then stripPrefix(Util.getOption(base), new_path) else NONE();

            if isSome(stripped) then
              newNames := listAppend(info_prefix, Util.getOption(stripped));
            elseif is_element then
              movedPath := SOME(new_path);
            else
              newNames := new_path;
            end if;
          end if;
        then
          ();

      else ();
    end match;
  end convertNames;

  function nodeRules
    input ConversionRules node;
    output list<ConversionRule> rules = node.modifiers;
  algorithm
    for rule in node.classRule :: UnorderedMap.valueList(node.elements) loop
      if isSome(rule) then
        rules := Util.getOption(rule) :: rules;
      end if;
    end for;
  end nodeRules;

  function dumpRules
    "Dumps a ConversionRules structure in a needlessly elaborate manner for debugging."
    input ConversionRules rules;
    input String indent = "";
  protected
    array<String> keys;
    array<ConversionRules> values;
    ConversionRule rule;
    list<ConversionRule> rest_rules = nodeRules(rules);
  algorithm
    keys := UnorderedMap.keyArray(rules.nodes);
    values := UnorderedMap.valueArray(rules.nodes);

    while not listEmpty(rest_rules) loop
      rule :: rest_rules := rest_rules;

      if listEmpty(rest_rules) and arrayEmpty(keys) then
        dumpRule(rule, indent + "└─");
      else
        dumpRule(rule, indent + "├─");
      end if;
    end while;

    for i in 1:arrayLength(keys) loop
      if i == arrayLength(keys) then
        print(indent + "└─");
        print(keys[i]);
        print("\n");
        dumpRules(values[i], indent + "  ");
      else
        print(indent + "├─");
        print(keys[i]);
        print("\n");
        dumpRules(values[i], indent + "│ ");
      end if;
    end for;
  end dumpRules;

  function dumpRule
    "Dumps a single conversion rule."
    input ConversionRule rule;
    input String indent;
  algorithm
    print(indent);

    () := match rule
      case ConversionRule.CLASS()
        algorithm
          print("convertClass: ");
          print(stringDelimitList(rule.newPath, "."));
        then
          ();

      case ConversionRule.CLASS_IF()
        algorithm
          print("convertClassIf: ");
        then
          ();

      case ConversionRule.ELEMENT()
        algorithm
          print("convertElement: ");
          print(rule.oldName);
          print(" => ");
          print(stringDelimitList(rule.newName, "."));
        then
          ();

      case ConversionRule.MODIFIERS()
        algorithm
          print("convertModifiers: ");
          print(List.toString(rule.oldMods, Dump.unparseElementArgStr, List.Style.FLAT_CURLY));
          print(" => ");
          print(List.toString(rule.newMods, Dump.unparseElementArgStr, List.Style.FLAT_CURLY));
        then
          ();

      case ConversionRule.MESSAGE()
        algorithm
          print("convertMessage: \"");
          print(rule.message);
          print("\"");
        then
          ();

    end match;

    print("\n");
  end dumpRule;

  function convertClass
    "Converts an Absyn.Class."
    input output Absyn.Class cls;
    input ConversionRules rules;
    input Env env;
  algorithm
    cls.body := convertClassDef(cls.body, rules, env, cls.info);
  end convertClass;

  function convertClassDef
    "Converts an Absyn.ClassDef."
    input output Absyn.ClassDef cdef;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match cdef
      local
        Absyn.TypeSpec ty;
        Absyn.Path path;
        NameInfo cls;

      case Absyn.ClassDef.PARTS()
        algorithm
          cdef.classParts := convertClassParts(cdef.classParts, rules, env, info);
          cdef.ann := list(convertAnnotation(a, rules, env) for a in cdef.ann);
        then
          ();

      case Absyn.ClassDef.DERIVED()
        algorithm
          (ty, cls) := convertTypeSpec(cdef.typeSpec, rules, env, info);
          cdef.typeSpec := ty;
          cdef.arguments := convertClassArgs(cdef.arguments, cls, rules, env, info);
          cdef.comment := convertComment(cdef.comment, rules, env);
        then
          ();

      case Absyn.ClassDef.CLASS_EXTENDS()
        algorithm
          cls := listHead(Util.getOption(lookupBaseClasses(env.scopes, rules, env.cache)));
          cdef.modifications := convertClassArgs(cdef.modifications, cls, rules, env, info);
          cdef.parts := convertClassParts(cdef.parts, rules, env, info);
          cdef.ann := list(convertAnnotation(a, rules, env) for a in cdef.ann);
        then
          ();

      case Absyn.ClassDef.ENUMERATION()
        algorithm
          cdef.comment := convertComment(cdef.comment, rules, env);
        then
          ();

      case Absyn.ClassDef.OVERLOAD()
        algorithm
          cdef.functionNames := list(convertPath(p, rules, env, info) for p in cdef.functionNames);
          cdef.comment := convertComment(cdef.comment, rules, env);
        then
          ();

      case Absyn.ClassDef.PDER()
        algorithm
          (path, cls) := convertPath(cdef.functionName, rules, env, info);
          cdef.functionName := path;
          cdef.vars := list(convertElementIdent(v, cls, rules, env.cache, info) for v in cdef.vars);
          cdef.comment := convertComment(cdef.comment, rules, env);
        then
          ();

      else ();
    end match;
  end convertClassDef;

  function convertComment
    "Converts the annotation in an optional Absyn.Comment."
    input output Option<Absyn.Comment> comment;
    input ConversionRules rules;
    input Env env;
  algorithm
    comment := match comment
      local
        Absyn.Annotation ann;
        Option<String> str;

      case SOME(Absyn.Comment.COMMENT(annotation_ = SOME(ann), comment = str))
        then SOME(Absyn.Comment.COMMENT(SOME(convertAnnotation(ann, rules, env)), str));
      else comment;
    end match;
  end convertComment;

  function convertOptAnnotation
    input output Option<Absyn.Annotation> ann;
    input ConversionRules rules;
    input Env env;
  algorithm
    if isSome(ann) then
      ann := SOME(convertAnnotation(Util.getOption(ann), rules, env));
    end if;
  end convertOptAnnotation;

  function convertAnnotation
    "Converts the expressions in an annotation."
    input output Absyn.Annotation ann;
    input ConversionRules rules;
    input Env env;
  algorithm
    ann.elementArgs := convertElementArgs(ann.elementArgs, NameInfo.UNKNOWN_NAME(), false, rules, env);
  end convertAnnotation;

  function convertClassParts
    "Converts a list of Absyn.ClassParts."
    input output list<Absyn.ClassPart> parts;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    parts := list(convertClassPart(p, rules, env, info) for p in parts);
  end convertClassParts;

  function convertClassPart
    "Converts an Absyn.ClassPart."
    input output Absyn.ClassPart part;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match part
      case Absyn.ClassPart.PUBLIC()
        algorithm
          part.contents := convertElementItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.PROTECTED()
        algorithm
          part.contents := convertElementItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.EQUATIONS()
        algorithm
          part.contents := convertEquationItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.INITIALEQUATIONS()
        algorithm
          part.contents := convertEquationItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.ALGORITHMS()
        algorithm
          part.contents := convertAlgorithmItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.INITIALALGORITHMS()
        algorithm
          part.contents := convertAlgorithmItems(part.contents, rules, env);
        then
          ();

      case Absyn.ClassPart.EXTERNAL()
        algorithm
          part.externalDecl := convertExternalDecl(part.externalDecl, rules, env, info);
          part.annotation_ := convertOptAnnotation(part.annotation_, rules, env);
        then
          ();

      else ();
    end match;
  end convertClassPart;

  function convertClassArgs
    "Converts a list of modifiers where a class is used."
    input output list<Absyn.ElementArg> args;
    input NameInfo cls;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    list<MovedModifier> moved;
  algorithm
    (args, moved) := convertElementArgs(args, cls, true, rules, env);

    for m in moved loop
      Error.addSourceMessage(Error.CONVERSION_MESSAGE,
        {stringDelimitList(m.path, ".") + " can't be modified here"}, info);
    end for;
  end convertClassArgs;

  function convertElementArgs
    "Converts a list of modifiers on the given class. isUse is false for a
     modifier on an element that already has a declaration."
    input output list<Absyn.ElementArg> args;
    input NameInfo cls;
    input Boolean isUse;
    input ConversionRules rules;
    input Env env;
    output list<MovedModifier> moved = {};
  protected
    list<Absyn.ElementArg> new_args, attached, attached_args = {}, res = {};
    list<MovedModifier> arg_moved;
    Option<Absyn.ElementArg> new_arg;
  algorithm
    (args, new_args) := applyModifierRules(args, cls, isUse, rules, env);

    for arg in args loop
      (new_arg, attached, arg_moved) := convertElementArg(arg, cls, rules, env);

      if isSome(new_arg) then
        res := Util.getOption(new_arg) :: res;
      end if;

      attached_args := List.append_reverse(attached, attached_args);
      moved := listAppend(arg_moved, moved);
    end for;

    args := addModifiers(listAppend(new_args, listReverse(attached_args)), listReverseInPlace(res));
  end convertElementArgs;

  function convertElementArg
    "Converts a modifier on the given class."
    input Absyn.ElementArg arg;
    input NameInfo cls;
    input ConversionRules rules;
    input Env env;
    output Option<Absyn.ElementArg> outArg = NONE();
    output list<Absyn.ElementArg> attached = {} "Modifiers that were moved to another element in the class";
    output list<MovedModifier> moved = {};
  protected
    Absyn.ElementArg new_arg = arg;
  algorithm
    () := match new_arg
      local
        Absyn.ElementSpec spec;
        list<String> names, new_names;
        NameInfo element;
        Option<String> message;
        Option<list<String>> moved_path;
        Option<Absyn.Modification> mod;
        list<MovedModifier> mod_moved;

      case Absyn.ElementArg.MODIFICATION()
        algorithm
          names := AbsynUtil.pathToStringList(new_arg.path);
          (new_names, element, message, moved_path) := convertNames(names,
            lookupElement(listHead(names), cls, rules, env.cache), true, rules, env.cache);

          if isSome(message) and not hasMessage(cls, rules) then
            Error.addSourceMessage(Error.CONVERSION_MESSAGE, {Util.getOption(message)}, new_arg.info);
          end if;

          (mod, mod_moved) := convertModification(new_arg.modification, element, false, rules, env);

          for m in mod_moved loop
            (attached, moved) := attachModifier(m, element, attached, moved);
          end for;

          if isNone(new_arg.modification) or isSome(mod) then
            new_arg.path := AbsynUtil.stringListPath(new_names);
            new_arg.modification := mod;

            if isSome(moved_path) then
              moved := MovedModifier.MOVED_MODIFIER(Util.getOption(moved_path), new_arg) :: moved;
            else
              outArg := SOME(new_arg);
            end if;
          end if;
        then
          ();

      case Absyn.ElementArg.REDECLARATION()
        algorithm
          spec := convertElementSpec(new_arg.elementSpec, rules, env, new_arg.info);
          new_arg.elementSpec := convertElementSpecName(spec, cls, rules, env.cache, new_arg.info);
          new_arg.constrainClass := convertOption(new_arg.constrainClass, convertConstrainClass, rules, env, new_arg.info);
          outArg := SOME(new_arg);
        then
          ();

      case Absyn.ElementArg.INHERITANCEBREAK()
        algorithm
          new_arg.cnct := convertBreak(new_arg.cnct, cls, rules, env, new_arg.info);
          outArg := SOME(new_arg);
        then
          ();

      else
        algorithm
          outArg := SOME(arg);
        then
          ();
    end match;
  end convertElementArg;

  function attachModifier
    "Adds a moved modifier to the modifiers of the class that the given element
     is declared in, if that's the class it was moved to."
    input MovedModifier modifier;
    input NameInfo element;
    input output list<Absyn.ElementArg> attached;
    input output list<MovedModifier> moved;
  protected
    Option<list<String>> name;
  algorithm
    name := match element
      local
        list<String> base;

      case NameInfo.LIBRARY_NAME(base = SOME(base)) then stripPrefix(base, modifier.path);
      else NONE();
    end match;

    (attached, moved) := match (name, element)
      local
        list<String> names;

      case (SOME(names as _ :: _), NameInfo.LIBRARY_NAME())
        then (setModifierPath(AbsynUtil.stringListPath(listAppend(element.prefix, names)), modifier.arg) :: attached, moved);
      else (attached, modifier :: moved);
    end match;
  end attachModifier;

  function setModifierPath
    input Absyn.Path path;
    input output Absyn.ElementArg arg;
  algorithm
    () := match arg
      case Absyn.ElementArg.MODIFICATION()
        algorithm
          arg.path := path;
        then
          ();

      else ();
    end match;
  end setModifierPath;

  function hasMessage
    "Returns whether there is a convertMessage rule for something in a library."
    input NameInfo info;
    input ConversionRules rules;
    output Boolean res;
  algorithm
    res := match info
      local
        Option<String> message;

      case NameInfo.LIBRARY_NAME()
        algorithm
          (_, message) := applyRules(info.path, rules);
        then
          isSome(message);

      else false;
    end match;
  end hasMessage;

  function convertBreak
    "Converts the names in a break modifier, which are looked up in the base class."
    input output Absyn.Equation eq;
    input NameInfo cls;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match eq
      case Absyn.Equation.EQ_CONNECT()
        algorithm
          eq.connector1 := convertElementCref(eq.connector1, cls, rules, env, info);
          eq.connector2 := convertElementCref(eq.connector2, cls, rules, env, info);
        then
          ();

      else ();
    end match;
  end convertBreak;

  function convertElementName
    "Converts a name, given what it refers to."
    input output String name;
    input NameInfo info;
    input ConversionRules rules;
    input Cache cache;
          output Option<String> message;
  protected
    list<String> names;
  algorithm
    (names, _, message, _) := convertNames({name}, info, true, rules, cache);

    name := match names
      local
        String new_name;

      case {new_name} then new_name;
      else name;
    end match;
  end convertElementName;

  function convertElementIdent
    "Converts the name of an element that is looked up in the given class."
    input output String name;
    input NameInfo cls;
    input ConversionRules rules;
    input Cache cache;
    input SourceInfo info;
  protected
    Option<String> message;
  algorithm
    (name, message) := convertElementName(name, lookupElement(name, cls, rules, cache), rules, cache);

    if isSome(message) then
      Error.addSourceMessage(Error.CONVERSION_MESSAGE, {Util.getOption(message)}, info);
    end if;
  end convertElementIdent;

  function convertElementSpecName
    "Converts the name of a redeclared element in the given class."
    input output Absyn.ElementSpec spec;
    input NameInfo cls;
    input ConversionRules rules;
    input Cache cache;
    input SourceInfo info;
  algorithm
    () := match spec
      local
        Absyn.Class c;

      case Absyn.ElementSpec.CLASSDEF()
        algorithm
          c := spec.class_;
          spec.class_ := renameClass(c, convertElementIdent(AbsynUtil.className(c), cls, rules, cache, info));
        then
          ();

      case Absyn.ElementSpec.COMPONENTS()
        algorithm
          spec.components := list(convertComponentName(c, cls, rules, cache, info) for c in spec.components);
        then
          ();

      else ();
    end match;
  end convertElementSpecName;

  function convertComponentName
    input output Absyn.ComponentItem item;
    input NameInfo cls;
    input ConversionRules rules;
    input Cache cache;
    input SourceInfo info;
  protected
    Absyn.Component comp = item.component;
  algorithm
    comp.name := convertElementIdent(comp.name, cls, rules, cache, info);
    item.component := comp;
  end convertComponentName;

  function renameClass
    input output Absyn.Class cls;
    input String name;
  protected
    Absyn.ClassDef body = cls.body;
  algorithm
    cls.name := name;

    () := match body
      case Absyn.ClassDef.CLASS_EXTENDS()
        algorithm
          body.baseClassName := name;
          cls.body := body;
        then
          ();

      else ();
    end match;
  end renameClass;

  function convertEqMod
    "Converts the expressions in an Absyn.EqMod."
    input output Absyn.EqMod mod;
    input ConversionRules rules;
    input Env env;
  algorithm
    () := match mod
      case Absyn.EqMod.EQMOD()
        algorithm
          mod.exp := convertExp(mod.exp, rules, env, mod.info);
        then
          ();

      else ();
    end match;
  end convertEqMod;

  function convertModification
    "Converts an optional modification of the given class."
    input output Option<Absyn.Modification> mod;
    input NameInfo cls;
    input Boolean isUse;
    input ConversionRules rules;
    input Env env;
    output list<MovedModifier> moved;
  protected
    list<Absyn.ElementArg> elem_args, new_args;
    Absyn.EqMod eq_mod;
  algorithm
    (elem_args, eq_mod) := splitModification(mod);
    (new_args, moved) := convertElementArgs(elem_args, cls, isUse, rules, env);
    eq_mod := convertEqMod(eq_mod, rules, env);

    mod := match (new_args, eq_mod)
      case ({}, Absyn.EqMod.NOMOD()) guard listEmpty(elem_args) then mod;
      case ({}, Absyn.EqMod.NOMOD()) then NONE();
      else SOME(Absyn.Modification.CLASSMOD(new_args, eq_mod));
    end match;
  end convertModification;

  function applyModifierRules
    "Applies the convertModifiers rules for the library classes that a class is
     derived from. Rules that always add modifiers only apply where the library
     class itself is used."
    input output list<Absyn.ElementArg> args;
    input NameInfo cls;
    input Boolean isUse;
    input ConversionRules rules;
    input Env env;
    output list<Absyn.ElementArg> newArgs = {} "New modifiers, with the names after conversion";
  protected
    Boolean is_library_use;
    ConversionRules node;
    list<ConversionRule> mod_rules = {};
    list<Absyn.ElementArg> old_mods;
    UnorderedMap<String, Boolean> names;
    UnorderedMap<String, OptArg> found;
  algorithm
    is_library_use := match cls
      case NameInfo.LIBRARY_NAME() then isUse;
      else false;
    end match;

    if listEmpty(args) and not is_library_use then
      return;
    end if;

    for path in lookupLibraryClasses(cls, rules, env.cache) loop
      SOME(node) := lookupRuleNode(path, rules);
      mod_rules := listAppend(node.modifiers, mod_rules);
    end for;

    if listEmpty(mod_rules) then
      return;
    end if;

    mod_rules := listReverse(mod_rules);
    names := UnorderedMap.new<Boolean>(stringHashDjb2, stringEq);
    found := UnorderedMap.new<OptArg>(stringHashDjb2, stringEq);

    for rule in mod_rules loop
      ConversionRule.MODIFIERS(oldMods = old_mods) := rule;
      addModifierNames(old_mods, names);
    end for;

    args := takeModifiers(args, "", names, found);

    for rule in mod_rules loop
      newArgs := listAppend(convertModifier(rule, found, is_library_use, rules, env), newArgs);
    end for;

    newArgs := listReverse(newArgs);
  end applyModifierRules;

  function convertModifier
    "Returns the new modifiers from a convertModifiers rule."
    input ConversionRule rule;
    input UnorderedMap<String, OptArg> found "The old modifiers, NONE() for those that a rule has used";
    input Boolean isLibraryUse;
    input ConversionRules rules;
    input Env env;
    output list<Absyn.ElementArg> newArgs = {};
  protected
    type OptExp = Option<Absyn.Exp>;
    list<Absyn.ElementArg> old_mods, new_mods;
    Option<Absyn.ElementArg> arg;
    UnorderedMap<String, Option<Absyn.Exp>> placeholders;
    Option<Absyn.Exp> binding;
    String name;
    Boolean simplify, matched;
    SourceInfo info;
  algorithm
    ConversionRule.MODIFIERS(oldMods = old_mods, newMods = new_mods, simplify = simplify, info = info) := rule;
    matched := listEmpty(old_mods) and isLibraryUse;
    placeholders := UnorderedMap.new<OptExp>(stringHashDjb2, stringEq);

    for old_mod in old_mods loop
      name := AbsynUtil.pathString(AbsynUtil.elementArgName(old_mod));
      arg := UnorderedMap.getOrDefault(name, found, NONE());

      if isSome(arg) then
        matched := true;
        binding := convertOptExp(getElementArgBinding(Util.getOption(arg)), rules, env, info);
        UnorderedMap.add(name, NONE(), found);
      else
        binding := getElementArgBinding(old_mod);
      end if;

      UnorderedMap.add(name, binding, placeholders);
    end for;

    if matched then
      newArgs := list(replacePlaceholders(m, placeholders, simplify, info) for m in new_mods);
    end if;
  end convertModifier;

  function addModifierNames
    "Adds the names of modifiers to a table, and false for each prefix of them."
    input list<Absyn.ElementArg> args;
    input UnorderedMap<String, Boolean> names;
  protected
    String name;
  algorithm
    for arg in args loop
      name := "";

      for n in AbsynUtil.pathToStringList(AbsynUtil.elementArgName(arg)) loop
        name := if stringEmpty(name) then n else name + "." + n;

        if not UnorderedMap.contains(name, names) then
          UnorderedMap.add(name, false, names);
        end if;
      end for;

      UnorderedMap.add(name, true, names);
    end for;
  end addModifierNames;

  function splitModification
    input Option<Absyn.Modification> mod;
    output list<Absyn.ElementArg> args;
    output Absyn.EqMod eqMod;
  algorithm
    (args, eqMod) := match mod
      case SOME(Absyn.Modification.CLASSMOD(args, eqMod)) then (args, eqMod);
      else ({}, Absyn.EqMod.NOMOD());
    end match;
  end splitModification;

  function takeModifiers
    "Moves the modifiers with the given names from a list of modifiers to found."
    input output list<Absyn.ElementArg> args;
    input String prefix;
    input UnorderedMap<String, Boolean> names;
    input UnorderedMap<String, OptArg> found;
  protected
    list<Absyn.ElementArg> res = {};
    Option<Absyn.ElementArg> kept;
  algorithm
    for arg in args loop
      kept := takeModifier(arg, prefix, names, found);

      if isSome(kept) then
        res := Util.getOption(kept) :: res;
      end if;
    end for;

    args := listReverseInPlace(res);
  end takeModifiers;

  function takeModifier
    input Absyn.ElementArg arg;
    input String prefix;
    input UnorderedMap<String, Boolean> names;
    input UnorderedMap<String, OptArg> found;
    output Option<Absyn.ElementArg> kept = SOME(arg) "What remains of the modifier";
  protected
    Absyn.ElementArg new_arg = arg;
    String name;
    list<Absyn.ElementArg> args;
    Absyn.EqMod eq_mod;
    Integer found_count = UnorderedMap.size(found);
  algorithm
    () := match new_arg
      case Absyn.ElementArg.MODIFICATION()
        algorithm
          name := prefix + AbsynUtil.pathString(new_arg.path);

          if UnorderedMap.contains(name, names) then
            (args, eq_mod) := splitModification(new_arg.modification);
            args := takeModifiers(args, name + ".", names, found);

            if UnorderedMap.getOrFail(name, names) and not UnorderedMap.contains(name, found) then
              UnorderedMap.add(name, SOME(arg), found);
              kept := NONE();
            elseif UnorderedMap.size(found) > found_count then
              new_arg.modification := SOME(Absyn.Modification.CLASSMOD(args, eq_mod));
              kept := if listEmpty(args) and isNone(getElementArgBinding(arg)) then NONE() else SOME(new_arg);
            end if;
          end if;
        then
          ();

      else ();
    end match;
  end takeModifier;

  function addModifiers
    "Adds new modifiers to a list of modifiers, except for the elements that
     already have one."
    input list<Absyn.ElementArg> newArgs;
    input output list<Absyn.ElementArg> args;
  protected
    UnorderedMap<String, Boolean> names;
    UnorderedMap<String, ArgList> table;
    list<Absyn.ElementArg> res = {};
    list<String> rest;
    String parent;
  algorithm
    if listEmpty(newArgs) then
      return;
    end if;

    names := UnorderedMap.new<Boolean>(stringHashDjb2, stringEq);
    table := UnorderedMap.new<ArgList>(stringHashDjb2, stringEq);
    addModifierNames(newArgs, names);
    addToModifierTable(args, "", names, table);

    for arg in newArgs loop
      (parent, rest) := findModifier(AbsynUtil.pathToStringList(AbsynUtil.elementArgName(arg)), table);

      if not listEmpty(rest) then
        addToModifierTable({arg}, "", names, table);

        if stringEmpty(parent) then
          res := arg :: res;
        else
          UnorderedMap.add(parent, setModifierPath(AbsynUtil.stringListPath(rest), arg) ::
            UnorderedMap.getOrFail(parent, table), table);
        end if;
      end if;
    end for;

    args := insertModifiers(listAppend(res, args), "", table);
  end addModifiers;

  function addToModifierTable
    "Adds the modifiers with the given names to a table of the modifiers to
     insert in each modifier."
    input list<Absyn.ElementArg> args;
    input String prefix;
    input UnorderedMap<String, Boolean> names;
    input UnorderedMap<String, ArgList> table;
  protected
    String name;
  algorithm
    for arg in args loop
      () := match arg
        case Absyn.ElementArg.MODIFICATION()
          algorithm
            name := prefix + AbsynUtil.pathString(arg.path);

            if UnorderedMap.contains(name, names) then
              if not UnorderedMap.contains(name, table) then
                UnorderedMap.add(name, {}, table);
              end if;

              addToModifierTable(splitModification(arg.modification), name + ".", names, table);
            end if;
          then
            ();

        else ();
      end match;
    end for;
  end addToModifierTable;

  function findModifier
    "Finds the innermost modifier that contains the given element."
    input list<String> name;
    input UnorderedMap<String, ArgList> table;
    output String parent = "";
    output list<String> rest = name "The name in the parent, empty if the element itself has a modifier";
  protected
    String prefix = "";
    list<String> names = name;
  algorithm
    for n in name loop
      prefix := if stringEmpty(prefix) then n else prefix + "." + n;
      names := listRest(names);

      if UnorderedMap.contains(prefix, table) then
        parent := prefix;
        rest := names;
      end if;
    end for;
  end findModifier;

  function insertModifiers
    input output list<Absyn.ElementArg> args;
    input String prefix;
    input UnorderedMap<String, ArgList> table;
  algorithm
    args := list(insertModifier(a, prefix, table) for a in args);
  end insertModifiers;

  function insertModifier
    input output Absyn.ElementArg arg;
    input String prefix;
    input UnorderedMap<String, ArgList> table;
  protected
    String name;
    list<Absyn.ElementArg> args, new_args;
    Absyn.EqMod eq_mod;
  algorithm
    () := match arg
      case Absyn.ElementArg.MODIFICATION()
        algorithm
          name := prefix + AbsynUtil.pathString(arg.path);

          if UnorderedMap.contains(name, table) then
            new_args := UnorderedMap.getOrFail(name, table);
            UnorderedMap.add(name, {}, table);
            (args, eq_mod) := splitModification(arg.modification);
            args := insertModifiers(listAppend(new_args, args), name + ".", table);

            if not listEmpty(args) then
              arg.modification := SOME(Absyn.Modification.CLASSMOD(args, eq_mod));
            end if;
          end if;
        then
          ();

      else ();
    end match;
  end insertModifier;

  function getElementArgBinding
    "Returns the binding of a modifier, or NONE() if the modifier has no binding."
    input Absyn.ElementArg arg;
    output Option<Absyn.Exp> exp;
  protected
    Absyn.Exp e;
  algorithm
    exp := match arg
      case Absyn.ElementArg.MODIFICATION(modification =
          SOME(Absyn.Modification.CLASSMOD(eqMod = Absyn.EqMod.EQMOD(exp = e))))
        then SOME(e);

      else NONE();
    end match;
  end getElementArgBinding;

  function replacePlaceholders
    "Replaces placeholders with their respective values in a modifier."
    input output Absyn.ElementArg arg;
    input UnorderedMap<String, Option<Absyn.Exp>> placeholders;
    input Boolean simplify;
    input SourceInfo info;
  protected
    Absyn.Modification mod;
    list<Absyn.ElementArg> args;
    Absyn.EqMod eq_mod;
  algorithm
    () := match arg
      case Absyn.ElementArg.MODIFICATION(modification = SOME(mod))
        algorithm
          Absyn.Modification.CLASSMOD(args, eq_mod) := mod;
          args := list(replacePlaceholders(a, placeholders, simplify, info) for a in args);
          eq_mod := replacePlaceholdersEqMod(eq_mod, placeholders, simplify, {arg.info, info});
          arg.modification := SOME(Absyn.Modification.CLASSMOD(args, eq_mod));
        then
          ();

      else ();
    end match;
  end replacePlaceholders;

  function replacePlaceholdersEqMod
    "Replaces placeholders with their respective values in an Absyn.EqMod."
    input output Absyn.EqMod eqMod;
    input UnorderedMap<String, Option<Absyn.Exp>> placeholders;
    input Boolean simplify;
    input list<SourceInfo> info;
  algorithm
    () := match eqMod
      case Absyn.EqMod.EQMOD()
        algorithm
          eqMod.exp := AbsynUtil.traverseExp(eqMod.exp,
            function replacePlaceholdersExp(info = info), placeholders);

          if simplify then
            eqMod.exp := simplifyExp(eqMod.exp);
          end if;
        then
          ();

      else ();
    end match;
  end replacePlaceholdersEqMod;

  function replacePlaceholdersExp
    "Replaces placeholders with their respective values in an Absyn.Exp."
    input Absyn.Exp exp;
    input UnorderedMap<String, Option<Absyn.Exp>> placeholders;
    input list<SourceInfo> info;
    output Absyn.Exp outExp;
    output UnorderedMap<String, Option<Absyn.Exp>> outPlaceholders = placeholders;
  protected
    String name;
    Integer len;
    Option<Absyn.Exp> new_exp;
  algorithm
    outExp := match exp
      case Absyn.Exp.CREF(componentRef =
          Absyn.ComponentRef.CREF_IDENT(name = name, subscripts = {}))
        algorithm
          len := stringLength(name);

          // Placeholders have the form '%name%'
          if len > 4 and stringGet(name, 1) == 39 and stringGet(name, 2) == 37 and
                         stringGet(name, len - 1) == 37 and stringGet(name, len) == 39 then
            name := substring(name, 3, len - 2);
            new_exp := UnorderedMap.getOrDefault(name, placeholders, NONE());

            if isNone(new_exp) then
              Error.addMultiSourceMessage(Error.CONVERSION_MISSING_PLACEHOLDER_VALUE,
                {"%" + name + "%"}, info);
            end if;

            SOME(outExp) := new_exp;
          else
            outExp := exp;
          end if;
        then
          outExp;

      else exp;
    end match;
  end replacePlaceholdersExp;

  function convertTypeSpec
    "Converts an Absyn.TypeSpec, and returns what the type referred to before."
    input output Absyn.TypeSpec ty;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
          output NameInfo cls;
  protected
    Absyn.Path path;
  algorithm
    (path, cls) := convertPath(AbsynUtil.typeSpecPath(ty), rules, env, info);

    () := match ty
      case Absyn.TypeSpec.TPATH()
        algorithm
          ty.path := path;
          ty.arrayDim := convertOption(ty.arrayDim, convertSubscripts, rules, env, info);
        then
          ();

      case Absyn.TypeSpec.TCOMPLEX()
        algorithm
          ty.path := path;
          ty.typeSpecs := list(convertTypeSpec(t, rules, env, info) for t in ty.typeSpecs);
          ty.arrayDim := convertOption(ty.arrayDim, convertSubscripts, rules, env, info);
        then
          ();

      else ();
    end match;
  end convertTypeSpec;

  function convertElementItems
    "Converts a list of Absyn.ElementItems."
    input output list<Absyn.ElementItem> elements;
    input ConversionRules rules;
    input Env env;
  algorithm
    elements := list(convertElementItem(e, rules, env) for e in elements);

    // After converting elements we might end up with duplicate imports, for example:
    //   import SI = Modelica.SIunits;
    //   import Modelica.SIunits;
    // becomes after conversion:
    //   import Modelica.Units.SI; // After simplification of SI = Modelica.Units.SI
    //   import Modelica.Units.SI;
    // To avoid issues we filter out such duplicate imports here.
    elements := filterDuplicateImports(elements);
  end convertElementItems;

  function convertElementItem
    "Converts an Absyn.ElementItem."
    input output Absyn.ElementItem element;
    input ConversionRules rules;
    input Env env;
  algorithm
    () := match element
      case Absyn.ElementItem.ELEMENTITEM()
        algorithm
          element.element := convertElement(element.element, rules, env);
        then
          ();

      else ();
    end match;
  end convertElementItem;

  function convertElement
    "Converts an Absyn.Element."
    input output Absyn.Element element;
    input ConversionRules rules;
    input Env env;
  algorithm
    () := match element
      case Absyn.Element.ELEMENT()
        algorithm
          element.specification := convertElementSpec(element.specification, rules, env, element.info);

          if isRedeclare(element.redeclareKeywords) then
            element.specification := convertElementSpecName(element.specification,
              NameInfo.LOCAL_CLASS("", env.scopes), rules, env.cache, element.info);
          end if;

          element.constrainClass := convertOption(element.constrainClass,
            convertConstrainClass, rules, env, element.info);
        then
          ();

      case Absyn.Element.DEFINEUNIT()
        algorithm
          element.args := list(convertNamedArg(a, NameInfo.UNKNOWN_NAME(), rules, env, element.info) for a in element.args);
        then
          ();

      else ();
    end match;
  end convertElement;

  function convertConstrainClass
    "Converts an Absyn.ConstrainClass."
    input output Absyn.ConstrainClass cc;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    cc.elementSpec := convertElementSpec(cc.elementSpec, rules, env, info);
    cc.comment := convertComment(cc.comment, rules, env);
  end convertConstrainClass;

  function convertElementSpec
    "Converts an Absyn.ElementSpec."
    input output Absyn.ElementSpec spec;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match spec
      local
        Absyn.TypeSpec ty;
        Absyn.Path path;
        NameInfo cls;

      case Absyn.ElementSpec.CLASSDEF()
        algorithm
          spec.class_ := convertClass(spec.class_, rules, classEnv(spec.class_, env));
        then
          ();

      case Absyn.ElementSpec.EXTENDS()
        algorithm
          (path, cls) := convertPath(spec.path, rules, env, info, true);
          spec.path := path;
          spec.elementArg := convertClassArgs(spec.elementArg, cls, rules, env, info);
          spec.annotationOpt := convertOptAnnotation(spec.annotationOpt, rules, env);
        then
          ();

      case Absyn.ElementSpec.IMPORT()
        algorithm
          spec.import_ := convertImport(spec.import_, rules, info);
          spec.comment := convertComment(spec.comment, rules, env);
        then
          ();

      case Absyn.ElementSpec.COMPONENTS()
        algorithm
          (ty, cls) := convertTypeSpec(spec.typeSpec, rules, env, info);
          spec.typeSpec := ty;
          spec.components := list(convertComponentItem(c, cls, rules, env, info) for c in spec.components);
        then
          ();

      else ();
    end match;
  end convertElementSpec;

  function convertImport
    "Converts an Absyn.Import."
    input output Absyn.Import imp;
    input ConversionRules rules;
    input SourceInfo info;
  algorithm
    () := match imp
      case Absyn.Import.NAMED_IMPORT()
        algorithm
          imp.path := convertLibraryPath(imp.path, rules, info);
        then
          ();

      case Absyn.Import.QUAL_IMPORT()
        algorithm
          imp.path := convertLibraryPath(imp.path, rules, info);
        then
          ();

      case Absyn.Import.UNQUAL_IMPORT()
        algorithm
          imp.path := convertLibraryPath(imp.path, rules, info);
        then
          ();

      case Absyn.Import.GROUP_IMPORT()
        algorithm
          imp.prefix := convertLibraryPath(imp.prefix, rules, info);
        then
          ();

      else ();
    end match;

    imp := simplifyImport(imp);
  end convertImport;

  function simplifyImport
    "Simplifies imports like `import C = A.B.C;` to `import A.B.C`"
    input output Absyn.Import imp;
  algorithm
    imp := match imp
      case Absyn.Import.NAMED_IMPORT()
        guard imp.name == AbsynUtil.pathLastIdent(imp.path)
        then Absyn.Import.QUAL_IMPORT(imp.path);

      else imp;
    end match;
  end simplifyImport;

  function filterDuplicateImports
    "Filters out duplicate imports in a list of elements."
    input list<Absyn.ElementItem> elements;
    output list<Absyn.ElementItem> outElements;
  protected
    UnorderedSet<Absyn.Path> imports;
  algorithm
    imports := UnorderedSet.new(AbsynUtil.pathHash, AbsynUtil.pathEqual, 1);
    outElements := list(e for e guard not importExists(e, imports) in elements);
  end filterDuplicateImports;

  function importExists
    input Absyn.ElementItem element;
    input UnorderedSet<Absyn.Path> imports;
    output Boolean exists;
  protected
    Absyn.Path path;
  algorithm
    exists := match element
      case Absyn.ElementItem.ELEMENTITEM(element = Absyn.Element.ELEMENT(
          specification = Absyn.ElementSpec.IMPORT(import_ = Absyn.Import.QUAL_IMPORT(path = path))))
        algorithm
          exists := UnorderedSet.contains(path, imports);

          if not exists then
            UnorderedSet.add(path, imports);
          end if;
        then
          exists;

      else false;
    end match;
  end importExists;

  function convertComponentItem
    "Converts an Absyn.ComponentItem."
    input output Absyn.ComponentItem comp;
    input NameInfo ty;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    comp.component := convertComponent(comp.component, ty, rules, env, info);
    comp.condition := convertOptExp(comp.condition, rules, env, info);
    comp.comment := convertComment(comp.comment, rules, env);
  end convertComponentItem;

  function convertComponent
    "Converts an Absyn.Component."
    input output Absyn.Component comp;
    input NameInfo ty;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    list<Absyn.ElementArg> args;
    Absyn.EqMod eq_mod;
  algorithm
    comp.arrayDim := convertSubscripts(comp.arrayDim, rules, env, info);

    (args, eq_mod) := splitModification(comp.modification);
    args := convertClassArgs(args, ty, rules, env, info);
    eq_mod := convertEqMod(eq_mod, rules, env);

    comp.modification := match (args, eq_mod)
      case ({}, Absyn.EqMod.NOMOD()) then NONE();
      else SOME(Absyn.Modification.CLASSMOD(args, eq_mod));
    end match;
  end convertComponent;

  function convertEquationItems
    "Converts a list of Absyn.EquationItems."
    input output list<Absyn.EquationItem> eqs;
    input ConversionRules rules;
    input Env env;
  algorithm
    eqs := list(convertEquationItem(eq, rules, env) for eq in eqs);
  end convertEquationItems;

  function convertEquationItem
    "Converts an Absyn.EquationItem."
    input output Absyn.EquationItem eq;
    input ConversionRules rules;
    input Env env;
  algorithm
    () := match eq
      case Absyn.EquationItem.EQUATIONITEM()
        algorithm
          eq.equation_ := convertEquation(eq.equation_, rules, env, eq.info);
          eq.comment := convertComment(eq.comment, rules, env);
        then
          ();

      else ();
    end match;
  end convertEquationItem;

  function convertEquation
    "Converts an Absyn.Equation."
    input output Absyn.Equation eq;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    Env body_env = env;
    Absyn.ForIterators iters;
  algorithm
    () := match eq
      case Absyn.Equation.EQ_IF()
        algorithm
          eq.ifExp := convertExp(eq.ifExp, rules, env, info);
          eq.equationTrueItems := convertEquationItems(eq.equationTrueItems, rules, env);
          eq.elseIfBranches := convertBranches(eq.elseIfBranches,
            function convertExp(info = info), convertEquationItems, rules, env);
          eq.equationElseItems := convertEquationItems(eq.equationElseItems, rules, env);
        then
          ();

      case Absyn.Equation.EQ_EQUALS()
        algorithm
          eq.leftSide := convertExp(eq.leftSide, rules, env, info);
          eq.rightSide := convertExp(eq.rightSide, rules, env, info);
        then
          ();

      case Absyn.Equation.EQ_PDE()
        algorithm
          eq.leftSide := convertExp(eq.leftSide, rules, env, info);
          eq.rightSide := convertExp(eq.rightSide, rules, env, info);
        then
          ();

      case Absyn.Equation.EQ_CONNECT()
        algorithm
          eq.connector1 := convertCref(eq.connector1, rules, env, info);
          eq.connector2 := convertCref(eq.connector2, rules, env, info);
        then
          ();

      case Absyn.Equation.EQ_FOR()
        algorithm
          (iters, body_env) := convertForIterators(eq.iterators, rules, env, info);
          eq.iterators := iters;
          eq.forEquations := convertEquationItems(eq.forEquations, rules, body_env);
        then
          ();

      case Absyn.Equation.EQ_WHEN_E()
        algorithm
          eq.whenExp := convertExp(eq.whenExp, rules, env, info);
          eq.whenEquations := convertEquationItems(eq.whenEquations, rules, env);
          eq.elseWhenEquations := convertBranches(eq.elseWhenEquations,
            function convertExp(info = info), convertEquationItems, rules, env);
        then
          ();

      case Absyn.Equation.EQ_NORETCALL()
        algorithm
          eq.functionArgs := convertFunctionArgs(eq.functionArgs, eq.functionName, rules, env, info);
          eq.functionName := convertCref(eq.functionName, rules, env, info);
        then
          ();

      else ();
    end match;
  end convertEquation;

  function convertAlgorithmItems
    "Converts a list of Absyn.AlgorithmItems."
    input output list<Absyn.AlgorithmItem> algs;
    input ConversionRules rules;
    input Env env;
  algorithm
    algs := list(convertAlgorithmItem(alg, rules, env) for alg in algs);
  end convertAlgorithmItems;

  function convertAlgorithmItem
    "Converts an Absyn.AlgorithmItem."
    input output Absyn.AlgorithmItem alg;
    input ConversionRules rules;
    input Env env;
  algorithm
    () := match alg
      case Absyn.AlgorithmItem.ALGORITHMITEM()
        algorithm
          alg.algorithm_ := convertAlgorithm(alg.algorithm_, rules, env, alg.info);
          alg.comment := convertComment(alg.comment, rules, env);
        then
          ();

      else ();
    end match;
  end convertAlgorithmItem;

  function convertAlgorithm
    "Converts an Absyn.Algorithm."
    input output Absyn.Algorithm alg;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    Env body_env = env;
    Absyn.ForIterators iters;
  algorithm
    () := match alg
      case Absyn.Algorithm.ALG_ASSIGN()
        algorithm
          alg.assignComponent := convertExp(alg.assignComponent, rules, env, info);
          alg.value := convertExp(alg.value, rules, env, info);
        then
          ();

      case Absyn.Algorithm.ALG_IF()
        algorithm
          alg.ifExp := convertExp(alg.ifExp, rules, env, info);
          alg.trueBranch := convertAlgorithmItems(alg.trueBranch, rules, env);
          alg.elseIfAlgorithmBranch := convertBranches(alg.elseIfAlgorithmBranch,
            function convertExp(info = info), convertAlgorithmItems, rules, env);
          alg.elseBranch := convertAlgorithmItems(alg.elseBranch, rules, env);
        then
          ();

      case Absyn.Algorithm.ALG_FOR()
        algorithm
          (iters, body_env) := convertForIterators(alg.iterators, rules, env, info);
          alg.iterators := iters;
          alg.forBody := convertAlgorithmItems(alg.forBody, rules, body_env);
        then
          ();

      case Absyn.Algorithm.ALG_PARFOR()
        algorithm
          (iters, body_env) := convertForIterators(alg.iterators, rules, env, info);
          alg.iterators := iters;
          alg.parforBody := convertAlgorithmItems(alg.parforBody, rules, body_env);
        then
          ();

      case Absyn.Algorithm.ALG_WHILE()
        algorithm
          alg.boolExpr := convertExp(alg.boolExpr, rules, env, info);
          alg.whileBody := convertAlgorithmItems(alg.whileBody, rules, env);
        then
          ();

      case Absyn.Algorithm.ALG_WHEN_A()
        algorithm
          alg.boolExpr := convertExp(alg.boolExpr, rules, env, info);
          alg.whenBody := convertAlgorithmItems(alg.whenBody, rules, env);
          alg.elseWhenAlgorithmBranch := convertBranches(alg.elseWhenAlgorithmBranch,
            function convertExp(info = info), convertAlgorithmItems, rules, env);
        then
          ();

      case Absyn.Algorithm.ALG_NORETCALL()
        algorithm
          alg.functionArgs := convertFunctionArgs(alg.functionArgs, alg.functionCall, rules, env, info);
          alg.functionCall := convertCref(alg.functionCall, rules, env, info);
        then
          ();

      case Absyn.Algorithm.ALG_TRY()
        algorithm
          alg.body := convertAlgorithmItems(alg.body, rules, env);
          alg.elseBody := convertAlgorithmItems(alg.elseBody, rules, env);
        then
          ();

      else ();
    end match;
  end convertAlgorithm;

  function convertBranches<CondT, BodyT>
    "Generic function for converting if/when branches."
    input output list<tuple<CondT, BodyT>> branches;
    input CondFunc condFunc;
    input BodyFunc bodyFunc;
    input ConversionRules rules;
    input Env env;

    partial function CondFunc
      input output CondT cond;
      input ConversionRules rules;
      input Env env;
    end CondFunc;

    partial function BodyFunc
      input output BodyT body;
      input ConversionRules rules;
      input Env env;
    end BodyFunc;
  algorithm
    branches := list(
      (condFunc(Util.tuple21(b), rules, env),
       bodyFunc(Util.tuple22(b), rules, env))
      for b in branches
    );
  end convertBranches;

  function convertForIterators
    "Converts an Absyn.ForIterators, and adds the iterators to the environment."
    input output Absyn.ForIterators iters;
    input ConversionRules rules;
    input output Env env;
    input SourceInfo info;
  protected
    Absyn.ForIterators res = {};
  algorithm
    for iter in iters loop
      res := convertForIterator(iter, rules, env, info) :: res;
      env := iteratorEnv(AbsynUtil.iteratorName(iter), env);
    end for;

    iters := listReverseInPlace(res);
  end convertForIterators;

  function convertForIterator
    "Converts an Absyn.ForIterator."
    input output Absyn.ForIterator iter;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    iter.guardExp := convertOptExp(iter.guardExp, rules, env, info);
    iter.range := convertOptExp(iter.range, rules, env, info);
  end convertForIterator;

  function convertExternalDecl
    "Converts an Absyn.ExternalDecl."
    input output Absyn.ExternalDecl extDecl;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    if isSome(extDecl.output_) then
      extDecl.output_ := SOME(convertCref(Util.getOption(extDecl.output_), rules, env, info));
    end if;

    extDecl.args := convertExps(extDecl.args, rules, env, info);
    extDecl.annotation_ := convertOptAnnotation(extDecl.annotation_, rules, env);
  end convertExternalDecl;

  function convertExps
    "Converts a list of Absyn.Exps."
    input output list<Absyn.Exp> exps;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    exps := list(convertExp(e, rules, env, info) for e in exps);
  end convertExps;

  function convertOptExp
    "Converts an optional Absyn.Exp."
    input output Option<Absyn.Exp> exp;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    exp := match exp
      local
        Absyn.Exp e;

      case SOME(e) then SOME(convertExp(e, rules, env, info));
      else NONE();
    end match;
  end convertOptExp;

  function convertExp
    "Converts an Absyn.Exp."
    input output Absyn.Exp exp;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match exp
      case Absyn.Exp.STRING()
        algorithm
          exp.value := convertUris(exp.value, rules, env);
        then
          ();

      case Absyn.Exp.CREF()
        algorithm
          exp.componentRef := convertCref(exp.componentRef, rules, env, info);
        then
          ();

      case Absyn.Exp.BINARY()
        algorithm
          exp.exp1 := convertExp(exp.exp1, rules, env, info);
          exp.exp2 := convertExp(exp.exp2, rules, env, info);
        then
          ();

      case Absyn.Exp.UNARY()
        algorithm
          exp.exp := convertExp(exp.exp, rules, env, info);
        then
          ();

      case Absyn.Exp.LBINARY()
        algorithm
          exp.exp1 := convertExp(exp.exp1, rules, env, info);
          exp.exp2 := convertExp(exp.exp2, rules, env, info);
        then
          ();

      case Absyn.Exp.LUNARY()
        algorithm
          exp.exp := convertExp(exp.exp, rules, env, info);
        then
          ();

      case Absyn.Exp.RELATION()
        algorithm
          exp.exp1 := convertExp(exp.exp1, rules, env, info);
          exp.exp2 := convertExp(exp.exp2, rules, env, info);
        then
          ();

      case Absyn.Exp.IFEXP()
        algorithm
          exp.ifExp := convertExp(exp.ifExp, rules, env, info);
          exp.trueBranch := convertExp(exp.trueBranch, rules, env, info);
          exp.elseBranch := convertExp(exp.elseBranch, rules, env, info);
          exp.elseIfBranch := convertBranches(exp.elseIfBranch,
            function convertExp(info = info), function convertExp(info = info), rules, env);
        then
          ();

      case Absyn.Exp.CALL()
        algorithm
          exp.functionArgs := convertFunctionArgs(exp.functionArgs, exp.function_, rules, env, info);
          exp.function_ := convertCref(exp.function_, rules, env, info);
        then
          ();

      case Absyn.Exp.PARTEVALFUNCTION()
        algorithm
          exp.functionArgs := convertFunctionArgs(exp.functionArgs, exp.function_, rules, env, info);
          exp.function_ := convertCref(exp.function_, rules, env, info);
        then
          ();

      case Absyn.Exp.ARRAY()
        algorithm
          exp.arrayExp := convertExps(exp.arrayExp, rules, env, info);
        then
          ();

      case Absyn.Exp.MATRIX()
        algorithm
          exp.matrix := list(convertExps(e, rules, env, info) for e in exp.matrix);
        then
          ();

      case Absyn.Exp.RANGE()
        algorithm
          exp.start := convertExp(exp.start, rules, env, info);
          exp.step := convertOptExp(exp.step, rules, env, info);
          exp.stop := convertExp(exp.stop, rules, env, info);
        then
          ();

      case Absyn.Exp.TUPLE()
        algorithm
          exp.expressions := convertExps(exp.expressions, rules, env, info);
        then
          ();

      case Absyn.Exp.EXPRESSIONCOMMENT()
        algorithm
          exp.exp := convertExp(exp.exp, rules, env, info);
        then
          ();

      case Absyn.Exp.SUBSCRIPTED_EXP()
        algorithm
          exp.exp := convertExp(exp.exp, rules, env, info);
          exp.subscripts := convertSubscripts(exp.subscripts, rules, env, info);
        then
          ();

      else ();
    end match;
  end convertExp;

  function convertUris
    "Converts the class names in Modelica URIs in a string."
    input output String str;
    input ConversionRules rules;
    input Env env;
  protected
    String scheme = "modelica://";
    list<String> res = {};
    Boolean is_uri = false;
  algorithm
    if System.stringFind(str, scheme) < 0 then
      return;
    end if;

    for s in System.strtokIncludingDelimiters(str, scheme) loop
      res := (if is_uri then convertUriPath(s, rules, env) else s) :: res;
      is_uri := s == scheme;
    end for;

    str := stringAppendList(listReverseInPlace(res));
  end convertUris;

  function convertUriPath
    "Converts the class name that a string starts with."
    input output String str;
    input ConversionRules rules;
    input Env env;
  protected
    Integer len = stringLength(str), n = 0;
    list<String> path, new_path;
  algorithm
    while isNameChar(getChar(str, n + 1, len)) loop
      n := n + 1;
    end while;

    // The class name might be followed by a period that ends a sentence.
    while getChar(str, n, len) == 46 loop
      n := n - 1;
    end while;

    if n > 0 then
      path := parsePathList(substring(str, 1, n));
      new_path := convertNames(path, lookupEnvName(listHead(path), rules, globalEnv(env)), false, rules, env.cache);

      if not List.isEqualOnTrue(new_path, path, stringEq) then
        str := stringDelimitList(new_path, ".") + (if n < len then substring(str, n + 1, len) else "");
      end if;
    end if;
  end convertUriPath;

  function getChar
    input String str;
    input Integer index;
    input Integer len;
    output Integer c = if index < 1 or index > len then 0 else stringGet(str, index);
  end getChar;

  function isNameChar
    "Returns whether a character is a letter, a digit, an underscore or a period."
    input Integer c;
    output Boolean res;
  algorithm
    res := (c >= 97 and c <= 122) or (c >= 65 and c <= 90) or (c >= 48 and c <= 57) or c == 95 or c == 46;
  end isNameChar;

  function convertCref
    "Converts an Absyn.ComponentRef."
    input output Absyn.ComponentRef cref;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    cref := match cref
      case Absyn.ComponentRef.WILD() then cref;
      case Absyn.ComponentRef.ALLWILD() then cref;
      case Absyn.ComponentRef.CREF_FULLYQUALIFIED()
        then Absyn.ComponentRef.CREF_FULLYQUALIFIED(convertCrefNames(cref.componentRef,
          lookupEnvName(AbsynUtil.crefFirstIdent(cref.componentRef), rules, globalEnv(env)), false, rules, env, info));
      else convertCrefNames(cref, lookupEnvName(AbsynUtil.crefFirstIdent(cref), rules, env), false, rules, env, info);
    end match;
  end convertCref;

  function convertElementCref
    "Converts a cref that is looked up in the given class."
    input output Absyn.ComponentRef cref;
    input NameInfo cls;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    cref := convertCrefNames(cref,
      lookupElement(AbsynUtil.crefFirstIdent(cref), cls, rules, env.cache), true, rules, env, info);
  end convertElementCref;

  function convertCrefNames
    "Converts a cref, given what the first name in it refers to."
    input output Absyn.ComponentRef cref;
    input NameInfo first;
    input Boolean isElement;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    list<String> names, new_names;
    SubscriptsList subs;
    Option<SubscriptsList> new_subs;
    Option<String> message;
  algorithm
    (names, subs) := splitCref(cref);
    subs := list(convertSubscripts(s, rules, env, info) for s in subs);
    (new_names, _, message, _) := convertNames(names, first, isElement, rules, env.cache);

    if isSome(message) then
      Error.addSourceMessage(Error.CONVERSION_MESSAGE, {Util.getOption(message)}, info);
    end if;

    new_subs := moveSubscripts(names, new_names, subs);
    cref := if isSome(new_subs) then joinCref(new_names, Util.getOption(new_subs)) else joinCref(names, subs);
  end convertCrefNames;

  type SubscriptsList = list<list<Absyn.Subscript>>;

  function splitCref
    input Absyn.ComponentRef cref;
    output list<String> names;
    output SubscriptsList subscripts;
  algorithm
    (names, subscripts) := match cref
      case Absyn.ComponentRef.CREF_QUAL()
        algorithm
          (names, subscripts) := splitCref(cref.componentRef);
        then
          (cref.name :: names, cref.subscripts :: subscripts);

      case Absyn.ComponentRef.CREF_IDENT() then ({cref.name}, {cref.subscripts});
      case Absyn.ComponentRef.CREF_FULLYQUALIFIED() then splitCref(cref.componentRef);
      else ({}, {});
    end match;
  end splitCref;

  function joinCref
    input list<String> names;
    input SubscriptsList subscripts;
    output Absyn.ComponentRef cref;
  algorithm
    cref := if listEmpty(listRest(names)) then
        Absyn.ComponentRef.CREF_IDENT(listHead(names), listHead(subscripts))
      else
        Absyn.ComponentRef.CREF_QUAL(listHead(names), listHead(subscripts), joinCref(listRest(names), listRest(subscripts)));
  end joinCref;

  function moveSubscripts
    "Returns the subscripts for the new names in a cref. The names that differ are
     matched from the end. Returns NONE() if any subscripts would be lost."
    input list<String> names;
    input list<String> newNames;
    input SubscriptsList subscripts;
    output Option<SubscriptsList> newSubscripts = NONE();
  protected
    list<String> old_rest = names, new_rest = newNames;
    SubscriptsList subs = subscripts, prefix = {}, suffix = {};
    Boolean equal = true;
  algorithm
    while equal and not listEmpty(old_rest) and not listEmpty(new_rest) loop
      equal := listHead(old_rest) == listHead(new_rest);

      if equal then
        prefix := listHead(subs) :: prefix;
        subs := listRest(subs);
        old_rest := listRest(old_rest);
        new_rest := listRest(new_rest);
      end if;
    end while;

    subs := listReverse(subs);

    for n in new_rest loop
      suffix := (if listEmpty(subs) then {} else listHead(subs)) :: suffix;
      subs := List.restOrEmpty(subs);
    end for;

    for sub in subs loop
      if not listEmpty(sub) then
        return;
      end if;
    end for;

    newSubscripts := SOME(List.append_reverse(prefix, suffix));
  end moveSubscripts;

  function convertSubscripts
    "Converts a list of Absyn.Subscripts."
    input output list<Absyn.Subscript> subs;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    subs := list(convertSubscript(s, rules, env, info) for s in subs);
  end convertSubscripts;

  function convertSubscript
    "Converts an Absyn.Subscript."
    input output Absyn.Subscript sub;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    () := match sub
      case Absyn.Subscript.SUBSCRIPT()
        algorithm
          sub.subscript := convertExp(sub.subscript, rules, env, info);
        then
          ();

      else ();
    end match;
  end convertSubscript;

  function convertPath
    "Converts an Absyn.Path, and returns what it referred to before."
    input output Absyn.Path path;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
    input Boolean isBaseClass = false;
          output NameInfo element;
  protected
    list<String> names = AbsynUtil.pathToStringList(path), new_names;
    Boolean is_global = AbsynUtil.pathIsFullyQualified(path);
    Option<String> message;
    NameInfo first = NameInfo.UNKNOWN_NAME();
  algorithm
    first := if is_global then lookupEnvName(listHead(names), rules, globalEnv(env))
             elseif isBaseClass then lookupName(listHead(names), env.scopes, true, rules, env.cache)
             else lookupEnvName(listHead(names), rules, env);
    (new_names, element, message, _) := convertNames(names, first, false, rules, env.cache);

    if isSome(message) then
      Error.addSourceMessage(Error.CONVERSION_MESSAGE, {Util.getOption(message)}, info);
    end if;

    if not List.isEqualOnTrue(names, new_names, stringEq) then
      path := AbsynUtil.stringListPath(new_names);
      path := if is_global then AbsynUtil.makeFullyQualified(path) else path;
    end if;
  end convertPath;

  function convertLibraryPath
    "Converts the full name of something in a library."
    input output Absyn.Path path;
    input ConversionRules rules;
    input SourceInfo info;
  protected
    list<String> new_path;
    Option<String> message;
  algorithm
    (new_path, message) := applyRules(AbsynUtil.pathToStringList(path), rules);
    path := AbsynUtil.stringListPath(new_path);

    if isSome(message) then
      Error.addSourceMessage(Error.CONVERSION_MESSAGE, {Util.getOption(message)}, info);
    end if;
  end convertLibraryPath;

  function convertFunctionArgs
    "Converts an Absyn.FunctionArgs."
    input output Absyn.FunctionArgs args;
    input Absyn.ComponentRef function_;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  protected
    Env exp_env = env;
    Absyn.ForIterators iters;
    NameInfo fn = NameInfo.UNKNOWN_NAME();
  algorithm
    () := match args
      case Absyn.FunctionArgs.FUNCTIONARGS()
        algorithm
          args.args := convertExps(args.args, rules, env, info);

          if not listEmpty(args.argNames) then
            fn := lookupCref(function_, rules, env);
            args.argNames := list(convertNamedArg(a, fn, rules, env, info) for a in args.argNames);
          end if;
        then
          ();

      case Absyn.FunctionArgs.FOR_ITER_FARG()
        algorithm
          (iters, exp_env) := convertForIterators(args.iterators, rules, env, info);
          args.iterators := iters;
          args.exp := convertExp(args.exp, rules, exp_env, info);
        then
          ();

    end match;
  end convertFunctionArgs;

  function lookupCref
    "Looks up what a cref refers to."
    input Absyn.ComponentRef cref;
    input ConversionRules rules;
    input Env env;
    output NameInfo info;
  protected
    list<String> names = splitCref(cref);
  algorithm
    info := if listEmpty(names) then NameInfo.UNKNOWN_NAME() else
      lookupElements(listRest(names), lookupEnvName(listHead(names), rules,
        if AbsynUtil.crefIsFullyQualified(cref) then globalEnv(env) else env), rules, env.cache);
  end lookupCref;

  function convertNamedArg
    "Converts an Absyn.NamedArg."
    input output Absyn.NamedArg arg;
    input NameInfo function_;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;
  algorithm
    arg.argName := convertElementIdent(arg.argName, function_, rules, env.cache, info);
    arg.argValue := convertExp(arg.argValue, rules, env, info);
  end convertNamedArg;

  function convertOption<T>
    "Converts an optional value using the given conversion function."
    input output Option<T> opt;
    input OptFunc optFunc;
    input ConversionRules rules;
    input Env env;
    input SourceInfo info;

    partial function OptFunc
      input output T e;
      input ConversionRules rules;
      input Env env;
      input SourceInfo info;
    end OptFunc;
  protected
    T e;
  algorithm
    opt := match opt
      case SOME(e) then SOME(optFunc(e, rules, env, info));
      else opt;
    end match;
  end convertOption;

  // Functions for applying trivial simplifications when using convertModifiers with simplify = true.
  function simplifyExp
    input Absyn.Exp exp;
    output Absyn.Exp outExp;
  algorithm
    outExp := AbsynUtil.traverseExp(exp, simplifyExp_traverser, 0);
  end simplifyExp;

  function simplifyExp_traverser
    input Absyn.Exp exp;
    input Integer dummy;
    output Absyn.Exp outExp;
    output Integer outDummy = dummy;
  algorithm
    outExp := match exp
      case Absyn.Exp.BINARY()
        guard AbsynUtil.isLiteralExp(exp.exp1) and AbsynUtil.isLiteralExp(exp.exp2)
        then simplifyExpBinary(exp.exp1, exp.op, exp.exp2);

      case Absyn.Exp.UNARY()
        guard AbsynUtil.isLiteralExp(exp.exp)
        then simplifyExpUnary(exp.exp, exp.op);

      case Absyn.Exp.LBINARY()
        guard AbsynUtil.isLiteralExp(exp.exp1) and AbsynUtil.isLiteralExp(exp.exp2)
        then simplifyExpLBinary(exp.exp1, exp.op, exp.exp2);

      case Absyn.Exp.LUNARY()
        guard AbsynUtil.isLiteralExp(exp.exp)
        then simplifyExpLUnary(exp.exp, exp.op);

      case Absyn.Exp.RELATION()
        guard AbsynUtil.isLiteralExp(exp.exp1) and AbsynUtil.isLiteralExp(exp.exp2)
        then simplifyExpRelation(exp.exp1, exp.op, exp.exp2);

      case Absyn.Exp.IFEXP()
        guard AbsynUtil.isLiteralExp(exp.ifExp)
        then simplifyIfExp(exp.ifExp, exp.trueBranch, exp.elseBranch, exp.elseIfBranch);

      else exp;
    end match;
  end simplifyExp_traverser;

  function simplifyExpBinary
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match op
      case Absyn.Operator.ADD()    then simplifyExpBinaryAdd(exp1, op, exp2);
      case Absyn.Operator.SUB()    then simplifyExpBinarySub(exp1, op, exp2);
      case Absyn.Operator.MUL()    then simplifyExpBinaryMul(exp1, op, exp2);
      case Absyn.Operator.DIV()    then simplifyExpBinaryDiv(exp1, op, exp2);
      case Absyn.Operator.POW()    then simplifyExpBinaryPow(exp1, op, exp2);
      case Absyn.Operator.ADD_EW() then simplifyExpBinaryAdd(exp1, op, exp2);
      case Absyn.Operator.SUB_EW() then simplifyExpBinarySub(exp1, op, exp2);
      case Absyn.Operator.MUL_EW() then simplifyExpBinaryMul(exp1, op, exp2);
      case Absyn.Operator.DIV_EW() then simplifyExpBinaryDiv(exp1, op, exp2);
      case Absyn.Operator.POW_EW() then simplifyExpBinaryPow(exp1, op, exp2);
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinary;

  function simplifyExpBinaryAdd
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.INTEGER(exp1.value + exp2.value);
      case (Absyn.Exp.REAL(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) + stringReal(exp2.value)));
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(intReal(exp1.value) + stringReal(exp2.value)));
      case (Absyn.Exp.REAL(), Absyn.Exp.INTEGER())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) + intReal(exp2.value)));
      case (Absyn.Exp.STRING(), Absyn.Exp.STRING())
        then Absyn.Exp.STRING(exp1.value + exp2.value);
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinaryAdd;

  function simplifyExpBinarySub
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.INTEGER(exp1.value - exp2.value);
      case (Absyn.Exp.REAL(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) - stringReal(exp2.value)));
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(intReal(exp1.value) - stringReal(exp2.value)));
      case (Absyn.Exp.REAL(), Absyn.Exp.INTEGER())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) - intReal(exp2.value)));
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinarySub;

  function simplifyExpBinaryMul
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.INTEGER(exp1.value * exp2.value);
      case (Absyn.Exp.REAL(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) * stringReal(exp2.value)));
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(intReal(exp1.value) * stringReal(exp2.value)));
      case (Absyn.Exp.REAL(), Absyn.Exp.INTEGER())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) * intReal(exp2.value)));
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinaryMul;

  function simplifyExpBinaryDiv
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.REAL(String(exp1.value / exp2.value));
      case (Absyn.Exp.REAL(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) / stringReal(exp2.value)));
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())
        then Absyn.Exp.REAL(String(intReal(exp1.value) / stringReal(exp2.value)));
      case (Absyn.Exp.REAL(), Absyn.Exp.INTEGER())
        then Absyn.Exp.REAL(String(stringReal(exp1.value) / intReal(exp2.value)));
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinaryDiv;

  function simplifyExpBinaryPow
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match exp2
      // Exponentiation is probably best left as is, except for the special
      // cases a^0 = 1 and a^1 = a.
      case Absyn.Exp.INTEGER(value = 0) then Absyn.Exp.REAL("1.0");
      case Absyn.Exp.INTEGER(value = 1) then exp1;
      else Absyn.Exp.BINARY(exp1, op, exp2);
    end match;
  end simplifyExpBinaryPow;

  function simplifyExpUnary
    input Absyn.Exp exp;
    input Absyn.Operator op;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp, op)
      // -(n) => n (but not for Real, they're better kept as is due to being stored as strings).
      case (Absyn.Exp.INTEGER(), Absyn.Operator.UMINUS()) then Absyn.Exp.INTEGER(-exp.value);
      // -(-(exp)) => exp
      case (Absyn.Exp.UNARY(op = Absyn.Operator.UMINUS()), Absyn.Operator.UMINUS()) then exp.exp;
      else Absyn.Exp.UNARY(op, exp);
    end match;
  end simplifyExpUnary;

  function simplifyExpLBinary
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, op, exp2)
      case (Absyn.Exp.BOOL(), Absyn.Operator.AND(), Absyn.Exp.BOOL()) then Absyn.Exp.BOOL(exp1.value and exp2.value);
      case (Absyn.Exp.BOOL(), Absyn.Operator.OR(), Absyn.Exp.BOOL())  then Absyn.Exp.BOOL(exp1.value or exp2.value);
      else Absyn.Exp.LBINARY(exp1, op, exp2);
    end match;
  end simplifyExpLBinary;

  function simplifyExpLUnary
    input Absyn.Exp exp;
    input Absyn.Operator op;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp, op)
      // not false => true, not true => false
      case (Absyn.Exp.BOOL(), Absyn.Operator.NOT()) then Absyn.Exp.BOOL(not exp.value);
      // not (not exp) => exp
      case (Absyn.Exp.LUNARY(op = Absyn.Operator.UMINUS()), Absyn.Operator.UMINUS()) then exp.exp;
      else Absyn.Exp.LUNARY(op, exp);
    end match;
  end simplifyExpLUnary;

  function simplifyExpRelation
    input Absyn.Exp exp1;
    input Absyn.Operator op;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match op
      case Absyn.Operator.LESS() then simplifyExpLess(exp1, exp2);
      case Absyn.Operator.LESSEQ() then simplifyExpLessEq(exp1, exp2);
      case Absyn.Operator.GREATER() then simplifyExpGreater(exp1, exp2);
      case Absyn.Operator.GREATEREQ() then simplifyExpGreaterEq(exp1, exp2);
      case Absyn.Operator.EQUAL() then simplifyExpEqual(exp1, exp2);
      case Absyn.Operator.NEQUAL() then simplifyExpNotEqual(exp1, exp2);
      else Absyn.Exp.RELATION(exp1, op, exp2);
    end match;
  end simplifyExpRelation;

  function simplifyExpLess
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value < exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value < exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) < stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) < intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value < exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value < exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(false);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.LESS(), exp2);
    end match;
  end simplifyExpLess;

  function simplifyExpLessEq
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value <= exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value <= exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) <= stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) <= intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value <= exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value <= exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(true);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.LESSEQ(), exp2);
    end match;
  end simplifyExpLessEq;

  function simplifyExpGreater
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value > exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value > exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) > stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) > intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value > exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value > exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(false);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.GREATER(), exp2);
    end match;
  end simplifyExpGreater;

  function simplifyExpGreaterEq
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value >= exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value >= exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) >= stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) >= intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value >= exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value >= exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(true);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.GREATEREQ(), exp2);
    end match;
  end simplifyExpGreaterEq;

  function simplifyExpEqual
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value == exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value == exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) == stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) == intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value == exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value == exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(true);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.EQUAL(), exp2);
    end match;
  end simplifyExpEqual;

  function simplifyExpNotEqual
    input Absyn.Exp exp1;
    input Absyn.Exp exp2;
    output Absyn.Exp outExp;
  algorithm
    outExp := match (exp1, exp2)
      case (Absyn.Exp.INTEGER(), Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(exp1.value <> exp2.value);
      case (Absyn.Exp.REAL(),    Absyn.Exp.REAL())    then Absyn.Exp.BOOL(exp1.value <> exp2.value);
      case (Absyn.Exp.INTEGER(), Absyn.Exp.REAL())    then Absyn.Exp.BOOL(intReal(exp1.value) <> stringReal(exp2.value));
      case (Absyn.Exp.REAL(),    Absyn.Exp.INTEGER()) then Absyn.Exp.BOOL(stringReal(exp1.value) <> intReal(exp2.value));
      case (Absyn.Exp.BOOL(),    Absyn.Exp.BOOL())    then Absyn.Exp.BOOL(exp1.value <> exp2.value);
      case (Absyn.Exp.STRING(),  Absyn.Exp.STRING())  then Absyn.Exp.BOOL(exp1.value <> exp2.value);
      case (_, _) guard AbsynUtil.expEqual(exp1, exp2) then Absyn.Exp.BOOL(false);
      else Absyn.Exp.RELATION(exp1, Absyn.Operator.NEQUAL(), exp2);
    end match;
  end simplifyExpNotEqual;

  function simplifyIfExp
    input Absyn.Exp condition;
    input Absyn.Exp trueBranch;
    input Absyn.Exp elseBranch;
    input list<tuple<Absyn.Exp, Absyn.Exp>> elseIfBranches;
    output Absyn.Exp outExp;
  protected
    Absyn.Exp cond, true_branch;
    list<tuple<Absyn.Exp, Absyn.Exp>> rest_branches;
  algorithm
    outExp := match condition
      case Absyn.Exp.BOOL()
        algorithm
          if condition.value then
            // if true then exp else ... => exp
            outExp := trueBranch;
          elseif not listEmpty(elseIfBranches) then
            // if false then exp elseif cond then ... => if cond then ...
            (cond, true_branch) :: rest_branches := elseIfBranches;
            outExp := simplifyIfExp(cond, true_branch, elseBranch, rest_branches);
          else
            // if false then ... else exp => exp
            outExp := elseBranch;
          end if;
        then
          outExp;

      else Absyn.Exp.IFEXP(condition, trueBranch, elseBranch, elseIfBranches);
    end match;
  end simplifyIfExp;

  annotation(__OpenModelica_Interface="backend_tools");
end Conversion;
