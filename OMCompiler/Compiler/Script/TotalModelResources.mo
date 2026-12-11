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

encapsulated package TotalModelResources
" file:        TotalModelResources.mo
  package:     TotalModelResources
  description: Saves the files that a total model refers to with modelica:// URIs.

  A total model T.mo has the top-level packages that it uses as classes of T.mo,
  so modelica://P/x refers to x in the directory of T.mo (MLS 3.7, section 13.6).
  saveTotalModel thus copies the files that the URIs refer to into
  T_Resources/P/x and changes the URIs to modelica://P/T_Resources/P/x."

import Absyn;
import SCode;
import UnorderedMap;

protected
import AbsynUtil;
import Error;
import List;
import ProgramUtil;
import SCodeUtil;
import Settings;
import StringUtil;
import System;
import Testsuite;
import TotalModelResourcesExt;
import Util;

public
uniontype DirectoryUse
  "What external functions use from the directory of a directory annotation."
  record DIRECTORY_USE
    list<String> includes "The Include annotations, for an IncludeDirectory.";
    list<String> libraries "The Library names, for a LibraryDirectory.";
    list<String> packages "The top-level packages of the functions, for the libraries the package manager built.";
  end DIRECTORY_USE;
end DirectoryUse;

type Uses = UnorderedMap<String, DirectoryUse> "Directory URIs to what is used from them.";

function addDirectoryAnnotations
  "Gives the external functions and records of a program an IncludeDirectory,
   LibraryDirectory and SourceDirectory annotation where they use the default
   directory modelica://P/Resources/..., which refers to the directory of the
   saved file in a total model. Returns what is used from each directory."
  input output SCode.Program program;
  input Absyn.Program loadedProgram;
  output Uses uses = UnorderedMap.new<DirectoryUse>(stringHashDjb2, stringEq);
algorithm
  program := list(addElementDirectories(e, SCodeUtil.elementName(e), uses, loadedProgram) for e in program);
end addDirectoryAnnotations;

function copyResources
  "Copies the files that the modelica:// URIs of a program refer to into the
   directory <name>_Resources beside the file <name>.mo, and changes the URIs
   to refer to the copies. The program can be obfuscated: its URIs still have
   the original names, and names maps an original top-level name to its name
   in the program."
  input output SCode.Program program;
  input String fileName;
  input Uses uses;
  input list<String> packages "The original names of the top-level classes of the program.";
  input UnorderedMap<String, String> names;
  input String defaultPackage "The original name of the top-level class of the saved class.";
  input Absyn.Program loadedProgram;
protected
  String dir_name;
  Context context;
algorithm
  dir_name := StringUtil.stripFileExtension(System.basename(fileName)) + "_Resources";
  context := CONTEXT(System.dirname(fileName) + "/" + dir_name, dir_name, uses, packages, names,
    defaultPackage, loadedProgram, UnorderedMap.new<String>(stringHashDjb2, stringEq));
  program := list(SCodeUtil.mapElementExps(e, function copyExpResources(context = context)) for e in program);
end copyResources;

protected
uniontype Context
  record CONTEXT
    String directory "The directory to copy to.";
    String directoryName;
    Uses uses;
    list<String> packages;
    UnorderedMap<String, String> names;
    String defaultPackage;
    Absyn.Program loadedProgram;
    UnorderedMap<String, String> newUris "URIs that are done, to their new URIs.";
  end CONTEXT;
end Context;

function addElementDirectories
  input output SCode.Element element;
  input String topName;
  input Uses uses;
  input Absyn.Program loadedProgram;
protected
  SCode.Comment cmt;
algorithm
  () := match element
    case SCode.Element.CLASS()
      algorithm
        element.classDef := addClassDefDirectories(element.classDef, topName, uses, loadedProgram);

        if SCodeUtil.isRecord(element) then
          cmt := element.cmt;
          cmt.annotation_ := addDirectories(cmt.annotation_, topName, uses, loadedProgram);
          element.cmt := cmt;
        end if;
      then
        ();

    else ();
  end match;
end addElementDirectories;

function addClassDefDirectories
  input output SCode.ClassDef cdef;
  input String topName;
  input Uses uses;
  input Absyn.Program loadedProgram;
protected
  SCode.ExternalDecl ext_decl;
algorithm
  () := match cdef
    case SCode.ClassDef.PARTS()
      algorithm
        cdef.elementLst := list(addElementDirectories(e, topName, uses, loadedProgram) for e in cdef.elementLst);

        if isSome(cdef.externalDecl) then
          SOME(ext_decl) := cdef.externalDecl;
          ext_decl.annotation_ := addDirectories(ext_decl.annotation_, topName, uses, loadedProgram);
          cdef.externalDecl := SOME(ext_decl);
        end if;
      then
        ();

    case SCode.ClassDef.CLASS_EXTENDS()
      algorithm
        cdef.composition := addClassDefDirectories(cdef.composition, topName, uses, loadedProgram);
      then
        ();

    else ();
  end match;
end addClassDefDirectories;

function addDirectories
  input output Option<SCode.Annotation> ann;
  input String topName;
  input Uses uses;
  input Absyn.Program loadedProgram;
protected
  SCode.Mod mod;
  list<String> includes, libraries;
  String uri;
algorithm
  if isNone(ann) then
    return;
  end if;

  SOME(SCode.ANNOTATION(modification = mod)) := ann;
  includes := annotationStrings(mod, "Include");
  libraries := annotationStrings(mod, "Library");

  (mod, uri) := directoryAnnotation(mod, "IncludeDirectory", "Include", topName, not listEmpty(includes), {}, loadedProgram);
  addUse(uri, DIRECTORY_USE(includes, {}, {}), uses);

  (mod, uri) := directoryAnnotation(mod, "LibraryDirectory", "Library", topName, not listEmpty(libraries),
    {binariesDirectory(topName)}, loadedProgram);
  addUse(uri, DIRECTORY_USE({}, libraries, {topName}), uses);

  (mod, _) := directoryAnnotation(mod, "SourceDirectory", "Source", topName, not listEmpty(libraries), {}, loadedProgram);
  ann := SOME(SCode.ANNOTATION(mod));
end addDirectories;

function directoryAnnotation
  "Returns the URI of a directory annotation, and adds the annotation with the
   default directory if it is missing, used and the directory exists. The URI
   is empty if the annotation is missing and not added."
  input output SCode.Mod mod;
  input String name;
  input String defaultDirectory;
  input String topName;
  input Boolean used;
  input list<String> otherDirectories "If one of these exists, the default directory is used too.";
  input Absyn.Program loadedProgram;
  output String uri;
protected
  list<String> uris = annotationStrings(mod, name);
  String path;
algorithm
  if not listEmpty(uris) then
    uri := listHead(uris);
    return;
  end if;

  uri := "modelica://" + topName + "/Resources/" + defaultDirectory;
  path := resolveUri(uri, loadedProgram);

  if used and (System.directoryExists(path) or List.any(otherDirectories, directoryExists)) then
    mod := addSubMod(mod, SCode.SubMod.NAMEMOD(name, SCode.Mod.MOD(SCode.Final.NOT_FINAL(), SCode.Each.NOT_EACH(), {},
      SOME(Absyn.Exp.STRING(uri)), NONE(), Absyn.dummyInfo)));
  else
    uri := "";
  end if;
end directoryAnnotation;

function directoryExists
  input String path;
  output Boolean exists = System.directoryExists(path);
end directoryExists;

function addSubMod
  input output SCode.Mod mod;
  input SCode.SubMod submod;
algorithm
  mod := match mod
    case SCode.Mod.MOD()
      algorithm
        mod.subModLst := listAppend(mod.subModLst, {submod});
      then
        mod;

    else SCode.Mod.MOD(SCode.Final.NOT_FINAL(), SCode.Each.NOT_EACH(), {submod}, NONE(), NONE(), Absyn.dummyInfo);
  end match;
end addSubMod;

function annotationStrings
  "Returns the String or the array of Strings that is the value of a named annotation."
  input SCode.Mod mod;
  input String name;
  output list<String> strings = {};
protected
  String str;
  list<Absyn.Exp> exps;
algorithm
  () := match mod
    case SCode.Mod.MOD()
      algorithm
        for m in mod.subModLst loop
          if m.ident == name then
            strings := match m.mod
              case SCode.Mod.MOD(binding = SOME(Absyn.Exp.STRING(value = str))) then {str};
              case SCode.Mod.MOD(binding = SOME(Absyn.Exp.ARRAY(arrayExp = exps)))
                then list(stringValue(e) for e guard isString(e) in exps);
              else {};
            end match;
          end if;
        end for;
      then
        ();

    else ();
  end match;
end annotationStrings;

function isString
  input Absyn.Exp exp;
  output Boolean res;
algorithm
  res := match exp
    case Absyn.Exp.STRING() then true;
    else false;
  end match;
end isString;

function stringValue
  input Absyn.Exp exp;
  output String value;
algorithm
  Absyn.Exp.STRING(value = value) := exp;
end stringValue;

function addUse
  input String uri;
  input DirectoryUse use;
  input Uses uses;
protected
  DirectoryUse old;
algorithm
  if stringEmpty(uri) then
    return;
  end if;

  old := UnorderedMap.getOrDefault(uri, uses, DIRECTORY_USE({}, {}, {}));
  UnorderedMap.add(uri, DIRECTORY_USE(
    List.union(old.includes, use.includes),
    List.union(old.libraries, use.libraries),
    List.union(old.packages, use.packages)), uses);
end addUse;

function binariesDirectory
  "The directory where the package manager puts the libraries it builds for a package."
  input String topName;
  output String dir = Settings.getHomeDir(Testsuite.isRunning()) + "/.openmodelica/binaries/" + topName;
end binariesDirectory;

function resolveUri
  "Returns the path that a modelica:// URI refers to, or an empty string."
  input String uri;
  input Absyn.Program loadedProgram;
  output String path;
algorithm
  try
    path := ProgramUtil.getFullPathFromUri(loadedProgram, uri, false);
  else
    path := "";
  end try;
end resolveUri;

function copyExpResources
  input output Absyn.Exp exp;
  input SourceInfo info;
  input Context context;
algorithm
  exp := AbsynUtil.traverseExp(exp, function copyStringResource(info = info), context);
end copyExpResources;

function copyStringResource
  input output Absyn.Exp exp;
  input output Context context;
  input SourceInfo info;
protected
  String uri;
algorithm
  exp := match exp
    case Absyn.Exp.STRING(value = uri) guard StringUtil.startsWith(System.tolower(uri), "modelica:/")
      algorithm
        if not UnorderedMap.contains(uri, context.newUris) then
          UnorderedMap.add(uri, copyResource(uri, context, info), context.newUris);
        end if;
      then
        Absyn.Exp.STRING(UnorderedMap.getOrFail(uri, context.newUris));

    else exp;
  end match;
end copyStringResource;

function copyResource
  "Copies what a URI refers to and returns the URI of the copy, or the URI if
   it does not refer to a file."
  input String uri;
  input Context context;
  input SourceInfo info;
  output String newUri = uri;
protected
  String scheme, cls, path, pkg, mp, base, pkg_base, rel, src, dest, dir_name, authority;
  Option<DirectoryUse> use;
  list<String> includes, libraries, packages;
algorithm
  try
    (scheme, cls, path) := System.uriToClassAndPath(uri);
    pkg := listHead(System.strtok(cls, "."));
    mp := Settings.getModelicaPath(Testsuite.isRunning());
    base := ProgramUtil.getBasePathFromUri(scheme, cls, context.loadedProgram, mp, false);
    pkg_base := ProgramUtil.getBasePathFromUri(scheme, pkg, context.loadedProgram, mp, false);
    true := StringUtil.startsWith(base, pkg_base);
  else
    Error.addSourceMessage(Error.TOTAL_MODEL_RESOURCE_NOT_FOUND, {uri}, info);
    return;
  end try;

  src := base + path;
  use := UnorderedMap.get(uri, context.uses);

  if isNone(use) and not (System.regularFileExists(src) or System.directoryExists(src)) then
    Error.addSourceMessage(Error.TOTAL_MODEL_RESOURCE_NOT_FOUND, {uri}, info);
    return;
  end if;

  rel := if stringLength(base) > stringLength(pkg_base) then
    substring(base, stringLength(pkg_base) + 1, stringLength(base)) else "";
  rel := stripLeadingSlashes(rel + path);
  dir_name := UnorderedMap.getOrDefault(pkg, context.names, pkg);
  dest := context.directory + "/" + dir_name + (if stringEmpty(rel) then "" else "/" + rel);

  () := match use
    case SOME(DIRECTORY_USE(includes = includes, libraries = libraries, packages = packages))
      algorithm
        TotalModelResourcesExt.copyUsedFiles(src, dest, list(System.unescapedString(i) for i in includes),
          libraries, list(binariesDirectory(p) for p in packages));
      then
        ();

    else
      algorithm
        copyPath(src, dest);
      then
        ();
  end match;

  authority := if listMember(pkg, context.packages) then dir_name else
    UnorderedMap.getOrDefault(context.defaultPackage, context.names, context.defaultPackage);
  newUri := "modelica://" + authority + "/" + context.directoryName + "/" + dir_name +
    (if stringEmpty(rel) then "" else "/" + rel);
end copyResource;

function stripLeadingSlashes
  input output String str;
algorithm
  while StringUtil.startsWith(str, "/") loop
    str := if stringLength(str) == 1 then "" else substring(str, 2, stringLength(str));
  end while;
end stripLeadingSlashes;

function copyPath
  input String source;
  input String destination;
algorithm
  Util.createDirectoryTree(System.dirname(destination));

  if not System.copyPath(source, destination) then
    Error.addInternalError("Failed to copy " + source + " to " + destination, sourceInfo());
  end if;
end copyPath;

annotation(__OpenModelica_Interface="backend_tools");
end TotalModelResources;
