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

encapsulated package CevalScript
" file:        CevalScript.mo
  package:     CevalScript
  description: Constant propagation of expressions


  This module handles scripting.

  Input:
    Env: Environment with bindings
    Exp: Expression to evaluate
    Bool flag determines whether the current instantiation is implicit
    InteractiveSymbolTable is optional, and used in interactive mode, e.g. from OMShell

  Output:
    Value: The evaluated value
    InteractiveSymbolTable: Modified symbol table
    Subscript list : Evaluates subscripts and generates constant expressions."

// public imports
import Absyn;
import ProgramUtil;
import AbsynUtil;
import Ceval;
import CevalScriptOMSimulator;
import DAE;
import ErrorTypes;
import FCore;
import Interactive;
import Interactive.Access;
import SimCode;
import UnorderedMap;
import Values;

// protected imports
protected
import Autoconf;
import BaseHashSet;
import CevalFunction;
import CevalScriptBackend;
import ClassInf;
import ClassLoader;
import CodegenCFunctions;
import CodegenMidToC;
import CodegenWasmJitFunctions;
import Config;
import DAEUtil;
import Debug;
import Dump;
import Error;
import ErrorExt;
import ExecStat.{execStat,execStatReset};
import Expression;
import FBuiltin;
import FGraph;
import Flags;
import FlagsUtil;
import Memory;
import Global;
import Graph;
import HashSetString;
import Inst;
import InstFunction;
import InteractiveUtil;
import List;
import Lookup;
import Mod;
import NFApi;
import NFConvertDAE;
import NFFlatten;
import PackageManagement;
import Parser;
import Print;
import SCode;
import SCodeDump;
import SemanticVersion;
import Settings;
import SimCodeFunction;
import SimCodeFunctionUtil;
import DAEToMid;
import MidCode;
import StackOverflow;
import JSON;
import StringUtil;
import SymbolTable;
import System;
import Tpl;
import Types;
import Unzip;
import Util;
import ValuesUtil;
import MetaModelica.Dangerous.listReverseInPlace;

public function isCompleteFunction
"a function is complete if is:
 - not partial
 - not replaceable (without redeclare)
 - replaceable and called functions are not partial or not replaceable (without redeclare)"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path inFuncPath;
  output Boolean isComplete;
algorithm
 isComplete := matchcontinue(inCache, inEnv, inFuncPath)
   local
     FCore.Cache cache;
     FCore.Graph env;
     Absyn.Path fpath;

   // external functions are complete :)
   case (cache, env, fpath)
     algorithm
       (_, SCode.CLASS(classDef = SCode.PARTS(externalDecl = SOME(_))), _) := Lookup.lookupClass(cache, env, fpath);
     then
       true;

   // if is partial instantiation no function evaluation/generation
   case (_, _, _)
     algorithm
       true := System.getPartialInstantiation();
     then
       false;

   // partial functions are not complete!
   case (cache, env, fpath)
     algorithm
       (_, SCode.CLASS(partialPrefix = SCode.PARTIAL()), _) := Lookup.lookupClass(cache, env, fpath);
     then
       false;

   else true;

  end matchcontinue;
end isCompleteFunction;

public function compileModel "Compiles a model given a file-prefix, helper function to buildModel."
  input String fileprefix;
  input list<String> libs;
  input String workingDir = "";
  input list<String> makeVars = {};
protected
  String omhome = Settings.getInstallationDirectoryPath(),omhome_1 = System.stringReplace(omhome, "\"", "");
  String pd = Autoconf.pathDelimiter;
  String cdWorkingDir,setMakeVars,libsfilename,libs_str,s_call,winCompileMode,workDir = (if stringEq(workingDir, "") then "" else workingDir + pd), linkType = "dynamic";
  String fileDLL = workDir + fileprefix + Autoconf.dllExt,
         fileEXE = workDir + fileprefix + Autoconf.exeExt,
         fileLOG = workDir + fileprefix + ".log";
  Integer numParallel;
  Boolean isWindows = Autoconf.os == "Windows_NT";
  list<String> makeVarsNoBinding;
algorithm
  libsfilename := workDir + fileprefix + ".libs";
  libs_str := stringDelimitList(libs, " ");
  makeVarsNoBinding := makeVars; // OMC is stupid and wants to constant evaluate inputs with bindings for iterator variables...

  System.writeFile(libsfilename, libs_str);
  if isWindows then
    // We only need to set OPENMODELICAHOME on Windows, and set doesn't work in bash shells anyway
    // adrpo: 2010-10-05:
    //        whatever you do, DO NOT add a space before the && otherwise
    //        OPENMODELICAHOME that we set will contain a SPACE at the end!
    //        set OPENMODELICAHOME=DIR && actually adds the space between the DIR and &&
    //        to the environment variable! Don't ask me why, ask Microsoft.
    omhome := "set OPENMODELICAHOME=" + System.stringReplace(omhome_1, "/", "\\") + "&& ";
    setMakeVars := sum("set "+var+"&& " for var in makeVarsNoBinding);
    cdWorkingDir := if stringEmpty(workingDir) then "" else ("cd \"" + workingDir + "\"&& ");
    winCompileMode := if Testsuite.isRunning() then "serial" else "parallel";
    if Flags.getConfigEnum(Flags.LINK_TYPE) == 1 then
      linkType := "dynamic";
    elseif Flags.getConfigEnum(Flags.LINK_TYPE) == 2 then
      linkType := "static";
    end if;
    linkType := if Testsuite.isRunning() then "dynamic" else linkType;
    s_call := stringAppendList({omhome,cdWorkingDir,setMakeVars,"\"",omhome_1,pd,"share",pd,"omc",pd,"scripts",pd,"Compile","\""," ",fileprefix," ",Config.simulationCodeTarget()," ", System.openModelicaPlatform(), " ", winCompileMode, " ", linkType});
  else
    numParallel := if Testsuite.isRunning() then 1 else Config.noProc();
    cdWorkingDir := if stringEmpty(workingDir) then "" else (" -C \"" + workingDir + "\"");
    setMakeVars := sum(" "+var for var in makeVarsNoBinding);
    s_call := stringAppendList({Autoconf.make," -j",intString(numParallel),cdWorkingDir," -f ",fileprefix,".makefile",setMakeVars});
  end if;
  if Flags.isSet(Flags.DYN_LOAD) then
    Debug.traceln("compileModel: running " + s_call);
  end if;

  // remove .exe .dll .log!
  if System.regularFileExists(fileEXE) then
    0 := System.removeFile(fileEXE);
  end if;
  if System.regularFileExists(fileDLL) then
    0 := System.removeFile(fileDLL);
  end if;
  if System.regularFileExists(fileLOG) then
    0 := System.removeFile(fileLOG);
  end if;

  if Testsuite.isRunning() then
    System.appendFile(Testsuite.getTempFilesFile(),
      fileEXE + "\n" + fileDLL + "\n" + fileLOG + "\n" + fileprefix + ".o\n" + fileprefix + ".libs\n" +
      fileprefix + "_records.o\n" + fileprefix + "_res.mat\n");
  end if;

  // call the system command to compile the model!
  if System.systemCall(s_call,if isWindows then "" else fileLOG) <> 0 then
    // We failed, print error
    if System.regularFileExists(fileLOG) then
      Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {System.readFile(fileLOG)});
    elseif isWindows then
      // Check that it is a correct OPENMODELICAHOME, on Windows only
      s_call := stringAppendList({omhome_1,pd,"share",pd,"omc",pd,"scripts",pd,"Compile.bat"});
      if not System.regularFileExists(s_call) then
        Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {stringAppendList({"command ",s_call," not found. Check $OPENMODELICAHOME"})});
      end if;
    end if;
    if Flags.isSet(Flags.DYN_LOAD) then
      Debug.trace("compileModel: failed!\n");
    end if;
    fail();
  end if;

  if Flags.isSet(Flags.DYN_LOAD) then
    Debug.trace("compileModel: successful!\n");
  end if;
end compileModel;

public function loadFile "load the file or the directory structure if the file is named package.mo"
  input String inName;
  input String encoding;
  input Absyn.Program p;
  input Boolean checkUses;
  input Boolean notifyLoad;
  input Boolean requireExactVersion;
  input Boolean allowWithin = true;
  output Absyn.Program outProgram;
protected
  String dir,name=inName,filename,cname,prio,mp,msg;
  list<String> rest;
algorithm
  // If the name refers to a directory, try to load a package.mo inside it instead.
  if System.directoryExists(inName) then
    name := inName + Autoconf.pathDelimiter + "package.mo";
  end if;

  if not System.regularFileReadable(name) then
    if not System.regularFileExists(name) then
      msg := "file does not exist";
    else
      msg := "read access denied";
    end if;

    Error.addMessage(Error.LOAD_FILE_FAILED, {name, msg});
    fail();
  end if;

  (dir,filename) := Util.getAbsoluteDirectoryAndFile(name);
  if filename == "package.mo" or filename == "package.moc" then
    cname::rest := System.strtok(List.last(System.strtok(dir,"/"))," ");
    prio := stringDelimitList(rest, " ");
    // send "" priority if that is it, don't send "default"
    // see https://trac.openmodelica.org/OpenModelica/ticket/2422
    // prio = if_(stringEq(prio,""), "default", prio);
    mp := System.realpath(dir + "/../") + Autoconf.groupDelimiter + Settings.getModelicaPath(Testsuite.isRunning());
    (outProgram,true) := loadModel((Absyn.IDENT(cname),"loadFile automatically converted to loadModel",{prio},true)::{}, mp, p, true, notifyLoad, checkUses, requireExactVersion, filename == "package.moc", pathToFile=System.realpath(name));
    return;
  end if;
  outProgram := Parser.parse(name,encoding);
  if not allowWithin then
    checkTopClassWithin(outProgram, name);
  end if;
  ClassLoader.checkOnLoadMessage(outProgram);

  // Check if we have duplicate top level classes before calling checkUsesAndUpdateProgram()
  // which will update the program by repeatedly replacing duplicate classes with last one seen.
  if checkDuplicateTopLevelClasses(outProgram) then
    fail();
  end if;

  outProgram := checkUsesAndUpdateProgram(outProgram, p, checkUses, Settings.getModelicaPath(Testsuite.isRunning()), notifyLoad, requireExactVersion);
end loadFile;

protected function checkDuplicateTopLevelClasses
  input Absyn.Program program;
  output Boolean hasDuplicates = false;
protected
  Boolean skip;
  list<SourceInfo> infos;
  UnorderedMap<String, Absyn.Info> classInfoMap;
  Option<Absyn.Info> optClassInfo;
algorithm

  if listLength(program.classes) < 2 then
    return;
  end if;

  classInfoMap := UnorderedMap.new<Absyn.Info>(stringHashDjb2, stringEq);
  for cl in program.classes loop
    () := match cl
      case Absyn.CLASS(info=SOURCEINFO())
        algorithm
          // If the class comes from the interactive env or builtin files, ignore it.
          skip := stringEq(cl.info.fileName,"<interactive>")
                  or stringEq(System.basename(cl.info.fileName), "ModelicaBuiltin.mo");

          if not skip then
            optClassInfo := UnorderedMap.get(cl.name, classInfoMap);

            if isSome(optClassInfo) then
              // It is a duplicate named top level class. Print error and return.
              infos := {Util.getOption(optClassInfo), cl.info};
              Error.addMultiSourceMessage(Error.DOUBLE_DECLARATION_OF_ELEMENTS, {cl.name}, infos);
              hasDuplicates := true;
              return;
            else
              // It is not a duplicate yet. Add it to the map and continue.
              UnorderedMap.add(cl.name, cl.info, classInfoMap);
            end if;

          end if;
        then ();
      else ();
    end match;
  end for;
end checkDuplicateTopLevelClasses;

protected function checkTopClassWithin
  input Absyn.Program program;
  input String filename;
algorithm
  if not AbsynUtil.withinEqual(program.within_, Absyn.Within.TOP()) then
    Error.addSourceMessage(Error.LIBRARY_UNEXPECTED_WITHIN,
      {AbsynUtil.withinString(Absyn.Within.TOP()), AbsynUtil.withinString(program.within_)},
      SOURCEINFO(filename, false, 1, 0, 1, 0, 0)
    );
    fail();
  end if;
end checkTopClassWithin;

protected function checkUsesAndUpdateProgram
  input Absyn.Program newp;
  input output Absyn.Program p;
  input Boolean checkUses;
  input String modelicaPath;
  input Boolean notifyLoad;
  input Boolean requireExactVersion;
  input Boolean mergeAST = false;
protected
  list<tuple<Absyn.Path,String,list<String>,Boolean>> modelsToLoad;
algorithm
  modelsToLoad := if checkUses then Interactive.getUsesAnnotationOrDefault(newp, requireExactVersion) else {};
  p := ProgramUtil.updateProgram(newp, p, mergeAST);
  (p, _) := loadModel(modelsToLoad, modelicaPath, p, false, notifyLoad, checkUses, requireExactVersion, false);
end checkUsesAndUpdateProgram;

public type ChosenVersion = tuple<String, String> "The path and the version of a library to load";

public function loadModel
  input list<tuple<Absyn.Path,String,list<String>,Boolean /* Only use the first entry on the OPENMODELICALIBRARY (MODELICAPATH in the language specification) */>> imodelsToLoad;
  input String modelicaPath;
  input Absyn.Program ip;
  input Boolean forceLoad;
  input Boolean notifyLoad;
  input Boolean checkUses;
  input Boolean requireExactVersion;
  input Boolean encrypted = false;
  input String pathToFile = "";
  input Option<UnorderedMap<String, ChosenVersion>> inherited = NONE() "The versions chosen for the library that uses these";
  output Absyn.Program pnew = ip;
  output Boolean success = true;
protected
  Boolean b;
  UnorderedMap<String, ChosenVersion> chosen;
algorithm
  PackageManagement.installCachedPackages();
  if pathToFile == "" and not forceLoad and inheritedCovers(inherited, imodelsToLoad, pnew) then
    SOME(chosen) := inherited;
  elseif pathToFile == "" then
    (chosen, success) := chooseVersions(imodelsToLoad, modelicaPath, pnew, forceLoad, requireExactVersion);
    if not success then
      return;
    end if;
  else
    chosen := UnorderedMap.new<ChosenVersion>(stringHashDjb2, stringEq);
  end if;

  for m in imodelsToLoad loop
    (pnew, b) := loadModel1(m, modelicaPath, forceLoad, notifyLoad,
      checkUses, requireExactVersion, encrypted, pathToFile, chosen, pnew);
    success := b and success;
  end for;
end loadModel;

protected function inheritedCovers
  "Whether the versions chosen for the library that uses these include all
   of them that are not loaded yet, in the versions they ask for. The solver
   may not have known these uses, e.g. for a library without metadata."
  input Option<UnorderedMap<String, ChosenVersion>> inherited;
  input list<tuple<Absyn.Path,String,list<String>,Boolean>> modelsToLoad;
  input Absyn.Program program;
  output Boolean covers = false;
protected
  UnorderedMap<String, ChosenVersion> chosen;
  String name, version;
  list<String> versions;
algorithm
  if isNone(inherited) then
    return;
  end if;
  SOME(chosen) := inherited;
  for m in modelsToLoad loop
    (_, _, versions, _) := m;
    name := AbsynUtil.pathFirstIdent(Util.tuple41(m));
    if not List.any(program.classes, function AbsynUtil.isClassNamed(inName = name)) then
      if not UnorderedMap.contains(name, chosen) then
        return;
      end if;
      (_, version) := UnorderedMap.getOrFail(name, chosen);
      if not (listEmpty(versions) or List.any(versions, function sameVersion(version = version))) then
        return;
      end if;
    end if;
  end for;
  covers := true;
end inheritedCovers;

protected function sameVersion
  input String wanted;
  input String version;
  output Boolean same = wanted == "default" or
    0 == SemanticVersion.compare(wanted, version, comparePrerelease=false);
end sameVersion;

protected function chooseVersions
  "The paths of the versions that the package solver chooses for the
   libraries to load and the libraries they use, all together."
  input list<tuple<Absyn.Path,String,list<String>,Boolean>> modelsToLoad;
  input String modelicaPath;
  input Absyn.Program program;
  input Boolean forceLoad;
  input Boolean requireExactVersion;
  output UnorderedMap<String, ChosenVersion> paths = UnorderedMap.new<ChosenVersion>(stringHashDjb2, stringEq);
  output Boolean success = true;
protected
  list<PackageManagement.Requirement> requirements = {};
  list<tuple<String, String>> loaded = {};
  list<PackageManagement.Selection> selected;
  list<PackageManagement.ResolveMessage> messages;
  list<PackageManagement.ConversionHint> conversions;
  list<String> names = {}, versions;
  String name, origin, error;
  Absyn.Path path;
  Boolean missing = false;
algorithm
  for m in modelsToLoad loop
    (path, origin, versions, _) := m;
    name := AbsynUtil.pathFirstIdent(path);
    names := name :: names;
    missing := missing or forceLoad or not List.any(program.classes, function AbsynUtil.isClassNamed(inName = name));
    requirements := PackageManagement.REQUIREMENT(name, versions, requireExactVersion, origin) :: requirements;
  end for;
  if not missing then
    return;
  end if;

  for cls in program.classes loop
    if not (forceLoad and listMember(AbsynUtil.className(cls), names)) then
      loaded := (AbsynUtil.className(cls), Util.getOptionOrDefault(AbsynUtil.getNamedAnnotationInClass(cls,
        Absyn.IDENT("version"), Interactive.getAnnotationStringValueOrFail), "")) :: loaded;
    end if;
  end for;

  (success, selected, messages, error, conversions) := PackageManagement.resolve(listReverse(requirements), loaded, false,
    requireExactVersion, Interactive.libraryMetadata, modelicaPath);
  if success and Flags.getConfigBool(Flags.INSTALL_MISSING_PACKAGES) and installMissing(messages, requireExactVersion) then
    (success, selected, _, error, conversions) := PackageManagement.resolve(listReverse(requirements), loaded, false,
      requireExactVersion, Interactive.libraryMetadata, modelicaPath);
  end if;
  if not success then
    Error.addMessage(Error.LOAD_MODEL_CONFLICT, {stringDelimitList(List.unique(list(r.origin for r in requirements)), ", "), error});
  end if;
  for c in conversions loop
    if usesVersion(c.origin, c.name, c.version, program) then
      Error.addMessage(Error.NOTIFY_LOAD_MODEL_CONVERSION, {c.origin, c.name, c.version, c.to});
    end if;
  end for;
  if not success then
    return;
  end if;

  for s in selected loop
    if not s.loaded and s.path <> "" then
      UnorderedMap.add(s.name, (s.path, s.version), paths);
    end if;
  end for;
end chooseVersions;

protected function installMissing
  "Installs the libraries that the solver found missing and the package index
   has. Returns true if any was installed."
  input list<PackageManagement.ResolveMessage> messages;
  input Boolean exactMatch;
  output Boolean installed = false;
protected
  list<String> names = {}, dirs;
  Boolean ok;
algorithm
  for m in messages loop
    if m.kind == "missing" and not listMember(m.name, names) then
      names := m.name :: names;
      if not listEmpty(PackageManagement.versionsThatProvideTheWanted(m.name, m.version, printError = false)) then
        (ok, dirs) := PackageManagement.installPackage(m.name, m.version, exactMatch,
          wasmABI = CodegenWasmJitFunctions.prebuiltExternalsABI());
        CodegenWasmJitFunctions.precompilePrebuiltModules(dirs);
        installed := ok or installed;
      end if;
    end if;
  end for;
end installMissing;

protected function usesVersion
  "Whether the top-level class cls uses version of library."
  input String cls;
  input String library;
  input String version;
  input Absyn.Program program;
  output Boolean b = false;
protected
  Absyn.Class c;
algorithm
  try
    c := List.find(program.classes, function AbsynUtil.isClassNamed(inName = cls));
    b := Util.getOptionOrDefault(Interactive.getUsedVersion(c, Absyn.IDENT(library)), "") == version;
  else
  end try;
end usesVersion;

protected function loadModel1
  input tuple<Absyn.Path,String,list<String>,Boolean> modelToLoad;
  input String modelicaPath;
  input Boolean forceLoad;
  input Boolean notifyLoad;
  input Boolean checkUses;
  input Boolean requireExactVersion;
  input Boolean encrypted;
  input String pathToFile;
  input UnorderedMap<String, ChosenVersion> chosen "Paths and versions to load";
  input output Absyn.Program program;
        output Boolean success = true;
protected
  list<tuple<Absyn.Path,String,list<String>,Boolean>> modelsToLoad;
  Boolean onlyCheckFirstModelicaPath;
  Absyn.Path path;
  list<String> versionsLst;
  String pathStr, versions, version, thisModelicaPath, dir, requestedBy;
  Absyn.Program pnew;
  ErrorTypes.MessageTokens msgTokens;
  Option<Absyn.Class> cl;
algorithm
  (path, requestedBy, versionsLst, onlyCheckFirstModelicaPath) := modelToLoad;
  if onlyCheckFirstModelicaPath then
    /* Using loadFile() */
    thisModelicaPath::_ := System.strtok(modelicaPath, Autoconf.groupDelimiter);
  else
    thisModelicaPath := modelicaPath;
  end if;
  try
    if checkModelLoaded(modelToLoad, program, forceLoad, NONE()) then
      pnew := Absyn.PROGRAM({}, Absyn.TOP());
      version := "";
      return;
    else
      if pathToFile=="" and UnorderedMap.contains(AbsynUtil.pathFirstIdent(path), chosen) then
        pnew := ClassLoader.loadClassFromPath(AbsynUtil.pathFirstIdent(path),
          Util.tuple21(UnorderedMap.getOrFail(AbsynUtil.pathFirstIdent(path), chosen)), encrypted);
      elseif pathToFile=="" then
        ClassLoader.notifyInstallable(AbsynUtil.pathFirstIdent(path), versionsLst);
        fail();
      else
        dir := System.dirname(pathToFile);
        cl := ClassLoader.loadClassFromMp(AbsynUtil.pathFirstIdent(path), System.dirname(dir), System.basename(dir), true, NONE(), encrypted);
        if (isSome(cl)) then
          pnew := Absyn.PROGRAM({Util.getOption(cl)}, Absyn.TOP());
        else
          pnew := Absyn.PROGRAM({}, Absyn.TOP());
        end if;
      end if;

      checkPatchedModelicaServices(AbsynUtil.pathFirstIdent(path), pnew);

      if notifyLoad and not forceLoad then
        version := getPackageVersion(path, pnew);
        msgTokens := {AbsynUtil.pathString(path), version, requestedBy};
        Error.addMessage(Error.NOTIFY_LOAD_MODEL_DUE_TO_USES, msgTokens);
        System.loadModelCallBack(AbsynUtil.pathFirstIdent(path));
      end if;
    end if;

    program := ProgramUtil.updateProgram(pnew, program);

    if checkUses then
      modelsToLoad := Interactive.getUsesAnnotationOrDefault(pnew, requireExactVersion);
      (program, success) := loadModel(modelsToLoad, modelicaPath, program, false, notifyLoad, checkUses,
        requireExactVersion, false, inherited = SOME(chosen));
    end if;
  else
    pathStr := AbsynUtil.pathString(path);
    versions := stringDelimitList(versionsLst, ",");
    msgTokens := {pathStr, versions, thisModelicaPath};
    if forceLoad then
      Error.addMessage(Error.LOAD_MODEL_FAILED, msgTokens);
      success := false;
    else
      Error.addMessage(Error.NOTIFY_LOAD_MODEL_FAILED, msgTokens);
    end if;
  end try;
end loadModel1;

protected function checkModelLoaded
  input tuple<Absyn.Path,String,list<String>,Boolean> tpl;
  input Absyn.Program p;
  input Boolean forceLoad;
  input Option<String> failNonLoad;
  output Boolean loaded;
algorithm
  loaded := matchcontinue (tpl, forceLoad, failNonLoad)
    local
      Absyn.Class cdef;
      String str1,str2,requestOrigin;
      Option<String> ostr2;
      Absyn.Path path;
      list<String> withoutConversion,withConversion;

    case (_, true, _) then false;
    case ((path,requestOrigin,str1::_,_), false, _)
      algorithm
        cdef := ProgramUtil.getPathedClassInProgram(path,p);
        ostr2 := AbsynUtil.getNamedAnnotationInClass(cdef,Absyn.IDENT("version"),Interactive.getAnnotationStringValueOrFail);
        (withoutConversion,withConversion) := Interactive.getConversionAnnotation(cdef);
        checkValidVersion(path,str1,ostr2,requestOrigin=requestOrigin,withConversion=withConversion,withoutConversion=withoutConversion);
      then true;
    case (_, _, NONE()) then false;
    case ((path,_,_,_), _, SOME(str2))
      algorithm
        str1 := AbsynUtil.pathString(path);
        Error.addMessage(Error.INST_NON_LOADED, {str1,str2});
      then false;
  end matchcontinue;
end checkModelLoaded;

protected function checkValidVersion
  input Absyn.Path path;
  input String version;
  input Option<String> actualVersion;
  input String requestOrigin;
  input list<String> withConversion;
  input list<String> withoutConversion;
protected
  String actualVersionStr, pathStr;
algorithm
  actualVersionStr := Util.getOptionOrDefault(actualVersion, "");
  pathStr := AbsynUtil.pathString(path);
  if 0 == SemanticVersion.compare(version, actualVersionStr, comparePrerelease=false) then
    return;
  end if;
  if not (SemanticVersion.isSemVer(actualVersionStr) and SemanticVersion.isSemVer(version)) then
    Error.addMessage(Error.LOAD_MODEL_DIFFERENT_VERSIONS, {pathStr, version, actualVersionStr});
    return;
  end if;
  for ver in withoutConversion loop
    if 0 == SemanticVersion.compare(version, ver, comparePrerelease=false) then
      Error.addMessage(Error.LOAD_MODEL_DIFFERENT_VERSIONS_WITHOUT_CONVERSION, {requestOrigin, pathStr, version, actualVersionStr});
      return;
    end if;
  end for;
  for ver in withConversion loop
    if 0 == SemanticVersion.compare(version, ver, comparePrerelease=false) then
      Error.addMessage(Error.LOAD_MODEL_DIFFERENT_VERSIONS_WITH_CONVERSION, {requestOrigin, pathStr, version, actualVersionStr});
      return;
    end if;
  end for;
  if SemanticVersion.compare(version, actualVersionStr) > 0 then
    Error.addMessage(Error.LOAD_MODEL_DIFFERENT_VERSIONS_NEWER, {pathStr, version, actualVersionStr});
  else
    Error.addMessage(Error.LOAD_MODEL_DIFFERENT_VERSIONS_OLDER, {pathStr, version, actualVersionStr});
  end if;
end checkValidVersion;

protected function checkPatchedModelicaServices
  "Checks if the library is ModelicaServices, and issues a warning if it
   doesn't appear to have been patched for use with OpenModelica."
  input String name;
  input Absyn.Program program;
protected
  Absyn.Class cls;
  Absyn.Algorithm alg;
  Absyn.ComponentRef fn;
algorithm
  if name == "ModelicaServices" then
    try
      // Try to look up ModelicaServices.ExternalReferences.loadResource.
      cls := ProgramUtil.getPathedClassInProgram(Absyn.Path.QUALIFIED("ModelicaServices",
        Absyn.Path.QUALIFIED("ExternalReferences", Absyn.Path.IDENT("loadResource"))), program);
      // Check if the first statement in the first algorithm section is a function call.
      Absyn.ClassPart.ALGORITHMS(contents = {Absyn.AlgorithmItem.ALGORITHMITEM(algorithm_ = alg)}) :=
        List.find(AbsynUtil.getClassPartsInClass(cls), AbsynUtil.isAlgorithmSection);
      Absyn.Algorithm.ALG_ASSIGN(value = Absyn.Exp.CALL(function_ = fn)) := alg;

      // Issue a warning if that function call is not a call to our uriToFilename.
      if AbsynUtil.crefString(fn) <> "OpenModelica.Scripting.uriToFilename" then
        Error.addMessage(Error.UNPATCHED_MODELICA_SERVICES, {});
      end if;
    else
    end try;
  end if;
end checkPatchedModelicaServices;

public function cevalInteractiveFunctions2
"defined in the interactive environment."
  input FCore.Cache cache;
  input FCore.Graph env;
  input String functionName;
  input list<Values.Value> args;
  input Absyn.Msg msg;
  output FCore.Cache outCache = cache;
  output Values.Value outValue;
algorithm
  outValue := matchcontinue (functionName, args)
    local
      String str,str1,str2,str3,token,cmd,encoding,filename,pathstr,name,res,workdir,from,to;
      list<Values.Value> vals, cvars;
      Absyn.Path path,classpath,className,parentClass;
      Absyn.Program p,newp,parsed;
      list<Absyn.Program> newps;
      DAE.Type ty;
      Values.Value v;
      Integer i;
      Access access;
      list<String> strs, strs1, strs2;
      Real r,r1,r2;
      Boolean bval, b, b1, mergeAST, includePartial, sort, requireExactVersion, allowWithin;
      Absyn.CodeNode codeNode;
      list<Absyn.Path> paths;
      list<Absyn.Class> classes;
      Absyn.Within within_;
      Config.LanguageStandard oldLanguageStd;
      list<ErrorTypes.TotalMessage> messages;

    case ("parseString",{Values.STRING(str1),Values.STRING(str2)})
      algorithm
        Absyn.PROGRAM(classes=classes,within_=within_) := Parser.parsestring(str1,str2);
        paths := list(Absyn.Path.IDENT(AbsynUtil.className(c)) for c in classes);
        paths := List.map1r(paths,AbsynUtil.joinWithinPath,within_);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("parseString",_)
      then ValuesMake.makeArray({});

    case ("parseFile",{Values.STRING(str1),Values.STRING(encoding)})
      algorithm
        // clear the errors before!
        Error.clearMessages() "Clear messages";
        Print.clearErrorBuf() "Clear error buffer";
        paths := Interactive.parseFile(str1, encoding);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("loadFileInteractiveQualified",{Values.STRING(str1),Values.STRING(encoding)})
      algorithm
        // clear the errors before!
        Error.clearMessages() "Clear messages";
        Print.clearErrorBuf() "Clear error buffer";
        paths := Interactive.parseFile(str1, encoding, updateProgram=true);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("loadFileInteractive",{Values.STRING(str1),Values.STRING(encoding),Values.BOOL(b),Values.BOOL(b1),Values.BOOL(requireExactVersion)})
      algorithm
        newp := loadFile(str1, encoding, SymbolTable.getAbsyn(), b, b1, requireExactVersion) "System.regularFileExists(name) => 0 &    Parser.parse(name) => p1 &" ;
        vals := List.map(Interactive.getTopClassnames(newp),ValuesMake.makeCodeTypeName);
        SymbolTable.setAbsyn(newp);
      then
        ValuesMake.makeArray(vals);

    case ("getSourceFile",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        str := Interactive.getSourceFile(path, SymbolTable.getAbsyn());
      then
        Values.STRING(str);

    case ("setSourceFile",{Values.CODE(Absyn.C_TYPENAME(path)),Values.STRING(str)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(path, SymbolTable.getAbsyn());
        if access >= Access.all then // i.e., The class is not encrypted.
          (b,p) := Interactive.setSourceFile(path, str, SymbolTable.getAbsyn());
          SymbolTable.setAbsyn(p);
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("basename",{Values.STRING(str)})
      then Values.STRING(System.basename(str));

    case ("dirname",{Values.STRING(str)})
      then Values.STRING(System.dirname(str));

    case ("codeToString",{Values.CODE(codeNode)})
      then Values.STRING(Dump.printCodeStr(codeNode));

    case ("typeOf",{Values.CODE(Absyn.C_VARIABLENAME(Absyn.CREF_IDENT(name = name)))})
      algorithm
        ty := Interactive.getTypeOfVariable(name, SymbolTable.getVars());
      then
        Values.STRING(TypesDump.unparseType(ty));

    case ("GC_set_max_heap_size",{Values.REAL(r)})
      algorithm
        Memory.setMaxHeapSize(r);
      then
        Values.BOOL(true);

    case ("GC_set_max_heap_size",{Values.INTEGER(i)})
      algorithm
        Memory.setMaxHeapSize(i);
      then
        Values.BOOL(true);

    case ("clear",{})
      algorithm
        SymbolTable.reset();
        NFApi.clearCache();
      then
        Values.BOOL(true);

    case ("clearProgram",{})
      algorithm
        SymbolTable.clearProgram();
        NFApi.clearCache();
      then
        Values.BOOL(true);

    case ("clearVariables",{})
      algorithm
        SymbolTable.setVars({});
      then
        Values.BOOL(true);

    case ("list", _) then listClass(args);
    case ("listFile", _) then listFile(args);

    case ("sortStrings",{Values.ARRAY(valueLst=vals)})
      algorithm
        strs := List.map(vals, ValuesUtil.extractValueString);
        strs := List.sort(strs, Util.strcmpBool);
      then
        ValuesMake.makeArray(List.map(strs,ValuesMake.makeString));

    case ("listVariables",{})
      then ValuesMake.makeArray(getVariableNames(SymbolTable.getVars(),{}));

    case ("setTempDirectoryPath",{Values.STRING(cmd)})
      algorithm
        // cmd = Util.rawStringToInputString(cmd);
        Settings.setTempDirectoryPath(cmd);
      then
        Values.BOOL(true);

    case ("getTempDirectoryPath",{})
      then Values.STRING(Settings.getTempDirectoryPath());

    case ("setEnvironmentVar",{Values.STRING(name), Values.STRING(str)})
      then Values.BOOL(System.setEnv(name, str, true) == 0);

    case ("getEnvironmentVar",{Values.STRING(name)})
      then Values.STRING(Util.makeValueOrDefault(System.readEnv, name, ""));

    case ("setInstallationDirectoryPath",{Values.STRING(cmd)})
      algorithm
        // cmd = Util.rawStringToInputString(cmd);
        Settings.setInstallationDirectoryPath(cmd);
      then
        Values.BOOL(true);

    case ("getInstallationDirectoryPath",{})
      then Values.STRING(Settings.getInstallationDirectoryPath());

    case ("getModelicaPath",{})
      then Values.STRING(Settings.getModelicaPath(Testsuite.isRunning()));

    case ("setModelicaPath",{Values.STRING(cmd)})
      algorithm
        // cmd = Util.rawStringToInputString(cmd);
        Settings.setModelicaPath(cmd);
      then
        Values.BOOL(true);

    case ("setModelicaPath",_)
      then Values.BOOL(false);

    case ("getHomeDirectoryPath",{})
      then Values.STRING(Settings.getHomeDir(Testsuite.isRunning()));

    case ("getLanguageStandard",{})
      then Values.STRING(Config.languageStandardString(Config.getLanguageStandard()));

    case ("reopenStandardStream",{Values.ENUM_LITERAL(index=i),Values.STRING(filename)})
      then Values.BOOL(System.reopenStandardStream(i-1,filename));

    case ("iconv",{Values.STRING(str),Values.STRING(from),Values.STRING(to)})
      then Values.STRING(System.iconv(str,from,to));

    case ("getCompiler",{})
      then Values.STRING(System.getCCompiler());

    case ("setCFlags",{Values.STRING(str)})
      algorithm
        System.setCFlags(str);
      then
        Values.BOOL(true);

    case ("getCFlags",{})
      then Values.STRING(System.getCFlags());

    case ("setCompiler",{Values.STRING(str)})
      algorithm
        System.setCCompiler(str);
      then
        Values.BOOL(true);

    case ("getCXXCompiler",{})
      then Values.STRING(System.getCXXCompiler());

    case ("setCXXCompiler",{Values.STRING(str)})
      algorithm
        System.setCXXCompiler(str);
      then
        Values.BOOL(true);

    case ("setCompilerFlags",{Values.STRING(str)})
      algorithm
        System.setCFlags(str);
      then
        Values.BOOL(true);

    case ("getLinker",{})
      then Values.STRING(System.getLinker());

    case ("setLinker",{Values.STRING(str)})
      algorithm
        System.setLinker(str);
      then
        Values.BOOL(true);

    case ("getLinkerFlags",{})
      then Values.STRING(System.getLDFlags());

    case ("setLinkerFlags",{Values.STRING(str)})
      algorithm
        System.setLDFlags(str);
      then
        Values.BOOL(true);

    case ("setCommandLineOptions",{Values.STRING(str)})
      algorithm
        strs := System.strtok(str, " ");
        {} := FlagsUtil.readArgs(strs);
        FlagsUtil.applyNumProcEnvironment();
        outCache := FCore.emptyCache();
      then
        Values.BOOL(true);

    case ("setCommandLineOptions",_)
      then Values.BOOL(false);

    case ("getCommandLineOptions", {})
      then ValuesMake.makeStringArray(FlagsUtil.unparseFlags());

    case ("getCommandLineOptions", _)
      then Values.META_FAIL();

    case ("clearCommandLineOptions", {})
      algorithm
        FlagsUtil.resetDebugFlags();
        FlagsUtil.resetConfigFlags();
      then
        Values.BOOL(true);

    case ("clearCommandLineOptions",_)
      then Values.BOOL(false);

    case ("clearDebugFlags",_)
      algorithm
        FlagsUtil.resetDebugFlags();
      then
        Values.BOOL(true);

    case ("clearDebugFlags",_)
      then Values.BOOL(false);

    case ("getConfigFlagValidOptions",{Values.STRING(str)})
      algorithm
        (strs1, str, strs2) := FlagsUtil.getValidOptionsAndDescription(str);
      then
        Values.TUPLE({
          ValuesMake.makeStringArray(strs1),
          Values.STRING(str),
          ValuesMake.makeStringArray(strs2)
        });

    case ("getConfigFlagValidOptions",{Values.STRING(_)})
      then
        Values.TUPLE({
          ValuesMake.makeArray({}),
          Values.STRING(""),
          ValuesMake.makeArray({})
        });

    case ("cd",{Values.STRING("")})
      then Values.STRING(System.pwd());

    case ("cd",{Values.STRING(str)})
      algorithm
        0 := System.cd(str);
      then
        Values.STRING(System.pwd());

    case ("cd",{Values.STRING(str)})
      algorithm
        false := System.directoryExists(str);
        res := stringAppendList({"Error, directory ",str," does not exist,"});
      then
        Values.STRING(res);

    case ("mkdir",{Values.STRING(str)})
      algorithm
        true := System.directoryExists(str);
      then
        Values.BOOL(true);

    case ("mkdir",{Values.STRING(str)})
      then Values.BOOL(Util.createDirectoryTree(str));

    case ("copy",{Values.STRING(str1),Values.STRING(str2)})
      then Values.BOOL(System.copyFile(str1,str2));

    case ("remove",{Values.STRING(str)})
      then Values.BOOL(System.removeDirectory(str));

    case ("getVersion",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT("OpenModelica")))})
      then Values.STRING(Settings.getVersionNr());

    case ("getVersion",{Values.CODE(Absyn.C_TYPENAME(path))})
      then Values.STRING(getPackageVersion(path,SymbolTable.getAbsyn()));

    case ("getTempDirectoryPath",{})
      then Values.STRING(Settings.getTempDirectoryPath());

    case ("system",{Values.STRING(str),Values.STRING(filename)})
      then Values.INTEGER(System.systemCall(str,filename));

    case ("system_parallel",{Values.ARRAY(valueLst=vals),Values.INTEGER(i)})
      algorithm
        strs := List.map(vals, ValuesUtil.extractValueString);
      then
        ValuesMake.makeIntArray(System.systemCallParallel(strs,i));

    case ("nan",{}) then Values.REAL(System.realNaN());

    case ("timerClear",{Values.INTEGER(i)})
      algorithm
        System.realtimeClear(i);
      then
        Values.NORETCALL();

    case ("timerTick",{Values.INTEGER(i)})
      algorithm
        System.realtimeTick(i);
      then
        Values.NORETCALL();

    case ("timerTock",{Values.INTEGER(i)})
      algorithm
        true := System.realtimeNtick(i) > 0;
      then
        Values.REAL(System.realtimeTock(i));

    case ("timerTock",_)
      then Values.REAL(-1.0);

    case ("timerAccumulated",{Values.INTEGER(i)})
      algorithm
        true := System.realtimeNtick(i) > 0;
      then
        Values.REAL(System.realtimeAccumulated(i));

    case ("timerAccumulated",_)
      then Values.REAL(-1.0);

    case ("readFile",{Values.STRING(str)})
      then Values.STRING(System.readFile(str));

    case ("readFile",_)
      then Values.STRING("");

    case ("writeFile",{Values.STRING(str),Values.STRING(str1),Values.BOOL(false)})
      algorithm
        System.writeFile(str,str1);
      then
        Values.BOOL(true);

    case ("writeFile",{Values.STRING(str),Values.STRING(str1),Values.BOOL(true)})
      algorithm
        System.appendFile(str, str1);
      then
        Values.BOOL(true);

    case ("writeFile",_)
      then Values.BOOL(false);

    case ("deleteFile",{Values.STRING(str)})
      then Values.BOOL(System.removeFile(str) == 0);

    case ("compareFiles",{Values.STRING(str1),Values.STRING(str2)})
      then Values.BOOL(System.fileContentsEqual(str1,str2));

    case ("compareFilesAndMove",{Values.STRING(str1),Values.STRING(str2)})
      algorithm
        true := System.regularFileExists(str1);
        b := System.regularFileExists(str2) and System.fileContentsEqual(str1,str2);
        b := if not b then System.rename(str1,str2) else System.removeFile(str1) == 0;
      then
        Values.BOOL(b);

    case ("compareFilesAndMove",_)
      then Values.BOOL(false);

    case ("getErrorString",{Values.BOOL(b)})
      then Values.STRING(Error.printMessagesStr(b));

    case ("countMessages",_)
      then Values.TUPLE({
        Values.INTEGER(Error.getNumMessages()),
        Values.INTEGER(Error.getNumErrorMessages()),
        Values.INTEGER(ErrorExt.getNumWarningMessages())
      });

    case ("clearMessages",{})
      algorithm
        Error.clearMessages();
      then
        Values.BOOL(true);

    case ("getMessagesStringInternal",{Values.BOOL(true)})
      algorithm
        messages := List.unique(Error.getMessages());
      then
        ValuesMake.makeArray(List.map(messages, errorToValue));

    case ("getMessagesStringInternal",{Values.BOOL(false)})
      then ValuesMake.makeArray(List.map(Error.getMessages(), errorToValue));

    case ("stringTypeName",{Values.STRING(str)})
      then Values.CODE(Absyn.C_TYPENAME(Parser.stringPath(str)));

    case ("stringVariableName",{Values.STRING(str)})
      then Values.CODE(Absyn.C_VARIABLENAME(Parser.stringCref(str)));

    case ("typeNameString",{Values.CODE(A=Absyn.C_TYPENAME(path=path))})
      then Values.STRING(AbsynUtil.pathString(path));

    case ("typeNameStrings",{Values.CODE(A=Absyn.C_TYPENAME(path=path))})
      then ValuesMake.makeArray(List.map(AbsynUtil.pathToStringList(path),ValuesMake.makeString));

    case ("getExternalFunctions",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        str := getExternalFunctions(path);
      then
        Values.STRING(str);

    case ("getExternalFunctions",_)
      then Values.STRING("");

    case ("getImportedNames",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        (vals, cvars) := getImportedNames(ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn()));
        v := Values.TUPLE({ValuesMake.makeArray(vals),ValuesMake.makeArray(cvars)});
      then
        v;

    case ("getImportedNames",_)
      then (Values.TUPLE({ValuesMake.makeArray({}),ValuesMake.makeArray({})}));

    case ("loadModel",{Values.CODE(Absyn.C_TYPENAME(path)),Values.ARRAY(valueLst=cvars),Values.BOOL(b),Values.STRING(str),Values.BOOL(requireExactVersion)})
      algorithm
        p := SymbolTable.getAbsyn();
        execStatReset();
        pathstr := Settings.getModelicaPath(Testsuite.isRunning());
        strs := List.map(cvars, ValuesUtil.extractValueString);
        /* If the user requests a custom version to parse as, set it up */
        oldLanguageStd := Config.getLanguageStandard();
        b1 := not stringEq(str,"");
        if b1 then
          Config.setLanguageStandard(Config.versionStringToStd(str));
        end if;
        (p,b) := loadModel({(path,"call to loadModel",strs,false)},pathstr,p,true,b,true,requireExactVersion,false);
        if b1 then
          Config.setLanguageStandard(oldLanguageStd);
        end if;
        Print.clearBuf();
        SymbolTable.setAbsyn(p);
        CodegenWasmJitFunctions.precompilePrebuiltModules(PackageManagement.installMissingWasmOfLoaded(list(AbsynUtil.classFilename(c) for c in p.classes), CodegenWasmJitFunctions.prebuiltExternalsABI()));
        execStat("loadModel("+AbsynUtil.pathString(path)+")");
        outCache := FCore.emptyCache();
      then
        Values.BOOL(b);

    case ("loadModel",Values.CODE(Absyn.C_TYPENAME(path))::_)
      algorithm
        pathstr := AbsynUtil.pathString(path);
        Error.addMessage(Error.LOAD_MODEL_ERROR, {pathstr});
      then
        Values.BOOL(false);

    case ("loadFile",Values.STRING(name)::Values.STRING(encoding)::Values.BOOL(b)::Values.BOOL(b1)::Values.BOOL(requireExactVersion)::Values.BOOL(allowWithin)::_)
      algorithm
        execStatReset();
        name := Testsuite.friendlyPath(name);
        newp := loadFile(name, encoding, SymbolTable.getAbsyn(), b, b1, requireExactVersion, allowWithin);
        execStat("loadFile("+name+")");
        SymbolTable.setAbsyn(newp);
        outCache := FCore.emptyCache();
      then
        Values.BOOL(true);

    case ("loadFile",_)
      then Values.BOOL(false);

    case ("loadFiles",Values.ARRAY(valueLst=vals)::Values.STRING(encoding)::Values.INTEGER(i)::Values.BOOL(b)::Values.BOOL(b1)::Values.BOOL(requireExactVersion)::Values.BOOL(allowWithin)::_)
      algorithm
        strs := List.mapMap(vals,ValuesUtil.extractValueString,Testsuite.friendlyPath);
        newps := Parser.parallelParseFilesToProgramList(strs,encoding,numThreads=i);
        newp := SymbolTable.getAbsyn();
        for p in newps loop
          str :: strs := strs;
          if not allowWithin then
            checkTopClassWithin(p, str);
          end if;
          newp := checkUsesAndUpdateProgram(p, newp, b, Settings.getModelicaPath(Testsuite.isRunning()), b1, requireExactVersion, false);
        end for;
        SymbolTable.setAbsyn(newp);
        outCache := FCore.emptyCache();
      then
        Values.BOOL(true);

    case ("loadFiles",_)
      algorithm
        // System.GC_enable();
      then Values.BOOL(false);

    case ("parseEncryptedPackage",Values.STRING(filename)::Values.STRING(workdir)::_)
      algorithm
        vals := {}; // make sure is initialized, see #9250
        str := System.pwd();
        try
          filename := System.realpath(filename);
          0 := System.cd(System.dirname(filename));
          (b, filename) := unZipEncryptedPackageAndCheckFile(workdir, filename, false);
          if b then
            // clear the errors before!
            Error.clearMessages() "Clear messages";
            Print.clearErrorBuf() "Clear error buffer";
            filename := Testsuite.friendlyPath(filename);
            paths := Interactive.parseFile(filename, "UTF-8");
            vals := List.map(paths,ValuesMake.makeCodeTypeName);
          end if;
        else
          b := false;
        end try;
        0 := System.cd(str);
      then
        ValuesMake.makeArray(vals);

    case ("parseEncryptedPackage",_)
      then
        ValuesMake.makeArray({});

    case ("loadEncryptedPackage",Values.STRING(filename)::Values.STRING(workdir)::Values.BOOL(bval)::Values.BOOL(b)::Values.BOOL(b1)::Values.BOOL(requireExactVersion)::_)
      algorithm
        str := System.pwd();
        try
          filename := System.realpath(filename);
          0 := System.cd(System.dirname(filename));
          (b, filename) := unZipEncryptedPackageAndCheckFile(workdir, filename, bval);
          if (b) then
            execStatReset();
            filename := Testsuite.friendlyPath(filename);
            p := SymbolTable.getAbsyn();
            newp := loadFile(filename, "UTF-8", p, b, b1, requireExactVersion);
            execStat("loadFile("+filename+")");
            SymbolTable.setAbsyn(newp);
          end if;
          outCache := FCore.emptyCache();
        else
          b := false;
        end try;
        0 := System.cd(str);
      then
        Values.BOOL(b);

    case ("loadEncryptedPackage",_)
      then Values.BOOL(false);

    case ("alarm",{Values.INTEGER(i)})
      then Values.INTEGER(System.alarm(i));

    case ("getClassNames", _) then getClassNames(args);

    case ("reloadClass",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(encoding)})
      algorithm
        Absyn.CLASS(info=SOURCEINFO(fileName=filename,lastModification=r2)) :=
          ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        (true,_,r1,_) := System.stat(filename);
        if not realEq(r1, r2) then
          reloadClass(filename, encoding);
        end if;
      then
        Values.BOOL(true);

    case ("reloadClass",{Values.CODE(Absyn.C_TYPENAME(classpath)),_})
      algorithm
        failure(ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn()));
        Error.addMessage(Error.LOAD_MODEL_ERROR, {AbsynUtil.pathString(classpath)});
      then
        Values.BOOL(false);

    case ("reloadClass",_)
      then Values.BOOL(false);

    case ("loadString",Values.STRING(str)::Values.STRING(name)::Values.STRING(encoding)::Values.BOOL(mergeAST)::Values.BOOL(b)::Values.BOOL(b1)::Values.BOOL(requireExactVersion)::_)
      algorithm
        str := if not (encoding == "UTF-8") then System.iconv(str, encoding, "UTF-8") else str;
        parsed := Parser.parsestring(str,name);
        newp := checkUsesAndUpdateProgram(parsed, SymbolTable.getAbsyn(), b,
          Settings.getModelicaPath(Testsuite.isRunning()), b1, requireExactVersion, mergeAST);
        SymbolTable.setAbsynLoaded(newp, parsed);
        outCache := FCore.emptyCache();
      then
        Values.BOOL(true);

    case ("loadString",_) then Values.BOOL(false);

    case ("help",{Values.STRING("")})
      then Values.STRING(FlagsUtil.printUsage());

    case ("help",{Values.STRING(str)})
      then Values.STRING(FlagsUtil.printHelp({str}));

    case ("getTimeStamp",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        Absyn.CLASS(info=SOURCEINFO(lastModification=r)) :=
          ProgramUtil.getPathedClassInProgram(classpath,SymbolTable.getAbsyn());
        str := System.ctime(r);
      then
        Values.TUPLE({Values.REAL(r),Values.STRING(str)});

    case ("getTimeStamp",_)
      then Values.TUPLE({Values.REAL(0.0),Values.STRING("")});

    case ("getClassRestriction",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        str := Interactive.getClassRestriction(classpath, SymbolTable.getAbsyn());
      then
        Values.STRING(str);

    case ("classAnnotationExists",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        b := ProgramUtil.getNamedAnnotationExp(classpath, SymbolTable.getAbsyn(), path, SOME(false), isSome);
      then
        Values.BOOL(b);

    case ("getBooleanClassAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        Absyn.BOOL(b) := ProgramUtil.getNamedAnnotationExp(classpath, SymbolTable.getAbsyn(), path, NONE(), Interactive.getAnnotationExp);
      then
        Values.BOOL(b);

    case ("getBooleanClassAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        Error.addMessage(Error.CLASS_ANNOTATION_DOES_NOT_EXIST,
          {AbsynUtil.pathString(path), AbsynUtil.pathString(classpath)});
      then
        fail();

    case ("strtok",{Values.STRING(str),Values.STRING(token)})
      algorithm
        strs := System.strtok(str, token);
      then
        ValuesMake.makeStringArray(strs);

    case ("stringSplit",{Values.STRING(str),Values.STRING(token)})
      algorithm
        strs := Util.stringSplitAtChar(str, token);
      then
        ValuesMake.makeStringArray(strs);

    case ("stringReplace",{Values.STRING(str1),Values.STRING(str2),Values.STRING(str3)})
      algorithm
        str := System.stringReplace(str1, str2, str3);
      then
        Values.STRING(str);

    /* Checks the installation of OpenModelica and tries to find common errors */
    case ("checkSettings",{}) then checkSettings();

    case ("echo",{v as Values.BOOL(bval)})
      algorithm
        Settings.setEcho(if bval then 1 else 0);
      then
        v;

    case ("numProcessors",{})
      then Values.INTEGER(Config.noProc());

    case ("runScript",{Values.STRING(str)})
      algorithm
        str := Testsuite.friendlyPath(str);
        res := Interactive.evaluate(Parser.parseexp(str), true);
      then
        Values.STRING(res);

    case ("runScript",_)
      then Values.STRING("Failed");

    case ("exit",{Values.INTEGER(i)})
      algorithm
        System.exit(i);
        /* Cannot reach here */
      then
        fail();

    case ("getMemorySize",{})
      then Values.REAL(System.getMemorySize());

    case ("getAllSubtypeOf",{
          Values.CODE(Absyn.C_TYPENAME(path)),
          Values.CODE(Absyn.C_TYPENAME(parentClass)),
          _, // qualified not used
          Values.BOOL(includePartial),
          Values.BOOL(sort)})
      algorithm
        paths := InteractiveUtil.getAllSubtypeOf(path, parentClass, SymbolTable.getAbsyn(), includePartial, sort);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("getReplaceableChoices", {
          Values.CODE(Absyn.C_TYPENAME(path)),
          Values.CODE(Absyn.C_TYPENAME(parentClass)),
          Values.BOOL(includePartial),
          Values.BOOL(sort)})
      then InteractiveUtil.getReplaceableChoices(path, parentClass, SymbolTable.getAbsyn(), includePartial, sort);

    // check for OMSimulator API calls
    case (_,_)
      then CevalScriptOMSimulator.ceval(functionName, args);

    else
      algorithm
        (outCache,v) := CevalScriptBackend.cevalInteractiveFunctions3(outCache,env,functionName,args,msg);
      then
        v;

 end matchcontinue;
end cevalInteractiveFunctions2;

protected function getVariableNames
  input list<InteractiveTypes.Variable> vars;
  input list<Values.Value> acc;
  output list<Values.Value> ovars;
algorithm
  ovars := match vars
    local
      list<InteractiveTypes.Variable> vs;
      String p;
    case {} then listReverse(acc);
    case InteractiveTypes.IVAR(varIdent = "$echo") :: vs
      then getVariableNames(vs,acc);
    case InteractiveTypes.IVAR(varIdent = p) :: vs
      then getVariableNames(vs,Values.CODE(Absyn.C_VARIABLENAME(Absyn.CREF_IDENT(p,{})))::acc);
  end match;
end getVariableNames;

public function getPackageVersion
  input Absyn.Path path;
  input Absyn.Program p;
  output String version = "";
protected
  Boolean evalParamAnn;
algorithm
  evalParamAnn := Config.getEvaluateParametersInAnnotations();
  Config.setEvaluateParametersInAnnotations(true);
  try
    Absyn.STRING(version) := ProgramUtil.getNamedAnnotationExp(path, p, Absyn.IDENT("version"), SOME(Absyn.STRING("")), Interactive.getAnnotationExp);
  else
    version := "";
  end try;
  Config.setEvaluateParametersInAnnotations(evalParamAnn);
end getPackageVersion;

protected function errorToValue
  input ErrorTypes.TotalMessage err;
  output Values.Value val;
algorithm
  val := match err
    local
      Absyn.Path msgpath;
      Values.Value tyVal,severityVal,infoVal;
      list<Values.Value> values;
      String message;
      String msg_str;
      Integer id;
      ErrorTypes.Severity severity;
      ErrorTypes.MessageType ty;
      SourceInfo info;
    case ErrorTypes.TOTALMESSAGE(ErrorTypes.MESSAGE(id,ty,severity,message),info)
      algorithm
        msg_str := message;
        msgpath := Absyn.FULLYQUALIFIED(Absyn.QUALIFIED("OpenModelica",Absyn.QUALIFIED("Scripting",Absyn.IDENT("ErrorMessage"))));
        tyVal := errorTypeToValue(ty);
        severityVal := errorLevelToValue(severity);
        infoVal := infoToValue(info);
        values := {infoVal,Values.STRING(msg_str),tyVal,severityVal,Values.INTEGER(id)};
      then Values.RECORD(msgpath,values,{"info","message","kind","level","id"},-1);
  end match;
end errorToValue;

protected function infoToValue
  input SourceInfo info;
  output Values.Value val;
algorithm
  val := match info
    local
      list<Values.Value> values;
      Absyn.Path infopath;
      Integer ls,cs,le,ce;
      String filename;
      Boolean readonly;
    case SOURCEINFO(filename,readonly,ls,cs,le,ce,_)
      algorithm
        infopath := Absyn.FULLYQUALIFIED(Absyn.QUALIFIED("OpenModelica",Absyn.QUALIFIED("Scripting",Absyn.IDENT("SourceInfo"))));
        values := {Values.STRING(filename),Values.BOOL(readonly),Values.INTEGER(ls),Values.INTEGER(cs),Values.INTEGER(le),Values.INTEGER(ce)};
      then Values.RECORD(infopath,values,{"fileName","readonly","lineStart","columnStart","lineEnd","columnEnd"},-1);
  end match;
end infoToValue;

protected function makeErrorEnumLiteral
  input String enumName;
  input String enumField;
  input Integer index;
  output Values.Value val;
  annotation(__OpenModelica_EarlyInline=true);
algorithm
  val := Values.ENUM_LITERAL(Absyn.FULLYQUALIFIED(Absyn.QUALIFIED("OpenModelica",Absyn.QUALIFIED("Scripting",Absyn.QUALIFIED(enumName,Absyn.IDENT(enumField))))),index);
end makeErrorEnumLiteral;

protected function errorTypeToValue
  input ErrorTypes.MessageType ty;
  output Values.Value val;
algorithm
  val := match ty
    case ErrorTypes.SYNTAX() then makeErrorEnumLiteral("ErrorKind","syntax",1);
    case ErrorTypes.GRAMMAR() then makeErrorEnumLiteral("ErrorKind","grammar",2);
    case ErrorTypes.TRANSLATION() then makeErrorEnumLiteral("ErrorKind","translation",3);
    case ErrorTypes.SYMBOLIC() then makeErrorEnumLiteral("ErrorKind","symbolic",4);
    case ErrorTypes.SIMULATION() then makeErrorEnumLiteral("ErrorKind","runtime",5);
    case ErrorTypes.SCRIPTING() then makeErrorEnumLiteral("ErrorKind","scripting",6);
    else
      algorithm
        print("errorTypeToValue failed\n");
      then fail();
  end match;
end errorTypeToValue;

protected function errorLevelToValue
  input ErrorTypes.Severity severity;
  output Values.Value val;
algorithm
  val := match severity
    case ErrorTypes.INTERNAL() then makeErrorEnumLiteral("ErrorLevel","internal",1);
    case ErrorTypes.ERROR() then makeErrorEnumLiteral("ErrorLevel","error",2);
    case ErrorTypes.WARNING() then makeErrorEnumLiteral("ErrorLevel","warning",3);
    case ErrorTypes.NOTIFICATION() then makeErrorEnumLiteral("ErrorLevel","notification",4);
    else
      algorithm
        print("errorLevelToValue failed\n");
      then fail();
  end match;
end errorLevelToValue;

protected function generateFunctionFileName
"@author adrpo:
 generate the function name from a path."
  input Absyn.Path functionPath;
  output String functionName;
protected
  String n1, n2;
algorithm
  functionName := AbsynUtil.pathStringUnquoteReplaceDot(functionPath, "_");

  if stringLength(functionName) > Global.maxFunctionFileLength then
    n1 := AbsynUtil.pathFirstIdent(functionPath);
    n2 := AbsynUtil.pathLastIdent(functionPath);
    functionName := System.unquoteIdentifier(n1 + "_" + n2);
    functionName := functionName + "_" + intString(tick());
  end if;
end generateFunctionFileName;

protected function getExternalFunctions
  "Describes every external \"C\" function in a library as JSON, for the
   package manager that builds wasm modules for them."
  input Absyn.Path className;
  output String json = "";
protected
  Absyn.Program program = SymbolTable.getAbsyn();
  list<tuple<Absyn.Path, list<Absyn.Path>>> classes;
  Absyn.Path path;
  list<Absyn.Path> fnPaths;
  list<SimCodeFunction.FunctionCode> fnCodes = {}, classCodes;
algorithm
  try
    classes := externalCFunctionPaths(className, ProgramUtil.getPathedClassInProgram(className, program), {});
  else
    Error.addMessage(Error.LOOKUP_ERROR, {AbsynUtil.pathString(className), "<TOP>"});
    return;
  end try;
  setGlobalRoot(Global.optionSimCode, NONE());
  for cls in listReverse(classes) loop
    (path, fnPaths) := cls;
    ErrorExt.setCheckpoint(getInstanceName());
    try
      classCodes := {};
      for p in fnPaths loop
        classCodes := List.consOption(elaborateFunctionCode(program, p), classCodes);
      end for;
      fnCodes := listAppend(classCodes, fnCodes);
      ErrorExt.delCheckpoint(getInstanceName());
    else
      ErrorExt.rollBack(getInstanceName());
      Error.addCompilerWarning("getExternalFunctions: skipping " + AbsynUtil.pathString(path) + ", which does not instantiate on its own.");
    end try;
  end for;
  json := describeExternalFunctions(listReverse(fnCodes));
end getExternalFunctions;

constant Integer prebuiltExternalsABI = 2
  "The interface of the call wrappers built from what getExternalFunctions
   describes: the index keys the modules by it.";

protected function describeExternalFunctions
  "The external \"C\" functions of `fnCodes` as JSON: each one's C name and the C
   types of its call in the specification's mapping, as the wasm-jit target
   declares the call, its Include annotations and include directories. One the
   wasm-jit target cannot call carries why instead."
  input list<SimCodeFunction.FunctionCode> fnCodes;
  output String json;
protected
  list<JSON> functions = {};
  list<tuple<String, JSON>> entry;
  JSON dirsJSON, includesJSON, pathJSON;
  list<String> params, includes, dirs;
  String ret, extName, language;
  Absyn.Path name;
  SimCodeFunction.Function f;
algorithm
  for fc in fnCodes loop
    _ := match fc
      case SimCodeFunction.FUNCTIONCODE(mainFunction = SOME(f as SimCodeFunction.EXTERNAL_FUNCTION(
          name = name, extName = extName, includes = includes, language = language)),
          makefileParams = SimCodeFunction.MAKEFILE_PARAMS(includes = dirs))
        guard not externalServedByOmc(f)
        algorithm
          dirsJSON := JSON.makeList(list(JSON.makeString(includeDirectory(d)) for d in dirs));
          includesJSON := JSON.makeList(list(JSON.makeString(i) for i in includes));
          pathJSON := JSON.makeString(AbsynUtil.pathString(AbsynUtil.makeNotFullyQualified(name)));
          try
            (params, ret) := externalCSignature(f);
            entry := {
              ("declare", JSON.makeBoolean(listEmpty(includes))),
              ("includeDirectories", dirsJSON),
              ("includes", includesJSON),
              ("name", JSON.makeString(if language == "FORTRAN 77" then extName + "_" else extName)),
              ("parameters", JSON.makeList(list(JSON.makeString(p) for p in params))),
              ("path", pathJSON),
              ("returns", if ret == "record" then JSON.makeNull() else JSON.makeString(ret))};
          else
            entry := {
              ("includeDirectories", dirsJSON),
              ("includes", includesJSON),
              ("path", pathJSON),
              ("unsupported", JSON.makeString(externalUnsupported(f)))};
          end try;
          // toString writes the pairs last to first.
          functions := JSON.LIST_OBJECT(listReverse(entry)) :: functions;
        then ();
      else ();
    end match;
  end for;
  json := JSON.toString(JSON.LIST_OBJECT({("functions", JSON.makeList(listReverse(functions))),
                                         ("abi", JSON.makeInteger(prebuiltExternalsABI))}));
end describeExternalFunctions;

protected function includeDirectory
  "A directory from the -I flags of a function's makefile parameters."
  input String flag;
  output String dir;
algorithm
  dir := System.trim(flag, "\"");
  if StringUtil.startsWith(dir, "-I") then
    dir := System.trim(substring(dir, 3, stringLength(dir)), "\"");
  end if;
end includeDirectory;

protected function externalScalarType
  "The C type a Modelica type maps to in an external call, as the wasm-jit
   target declares it: \"record\" for a record, which passes by pointer, and an
   array's element type. Fails for a type it cannot pass."
  input DAE.Type ty;
  output String cty;
  output Boolean isArray;
algorithm
  (cty, isArray) := match ty
    case DAE.T_INTEGER() then ("int", false);
    case DAE.T_BOOL() then ("int", false);
    case DAE.T_ENUMERATION() then ("int", false);
    case DAE.T_REAL() then ("double", false);
    case DAE.T_STRING() then ("const char*", false);
    case DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) then ("void*", false);
    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD())
      guard List.all(ty.varLst, recordFieldPasses)
      then ("record", false);
    case DAE.T_ARRAY()
      algorithm
        (cty, _) := externalScalarType(ty.ty);
        if cty == "record" then
          fail();
        end if;
      then (cty, true);
  end match;
end externalScalarType;

protected function recordFieldPasses
  "Whether the host can convert a record field: a scalar, a String, an array or
   a record of those."
  input DAE.Var field;
  output Boolean b;
protected
  String cty;
  Boolean isArray;
algorithm
  try
    (cty, isArray) := externalScalarType(field.ty);
    b := isArray or cty <> "void*";
  else
    b := match field.ty case DAE.T_ARRAY() then true; else false; end match;
  end try;
end recordFieldPasses;

protected function variablePasses
  input SimCodeFunction.Variable v;
  output Boolean b;
protected
  DAE.Type ty;
algorithm
  b := match v
    case SimCodeFunction.VARIABLE(ty = ty)
      algorithm
        try
          (_, _) := externalScalarType(ty);
          b := true;
        else
          b := match ty case DAE.T_ARRAY() then true; else false; end match;
        end try;
      then b;
    else false;
  end match;
end variablePasses;

protected function externalServedByOmc
  "Whether the wasm-jit target calls this in its own runtime: the string length
   and substring functions and scalar math, called with inputs only and
   returning the one output."
  input SimCodeFunction.Function f;
  output Boolean b = false;
protected
  list<String> ins, outs;
  list<SimCodeFunction.Variable> funArgs, outVars;
  list<SimCodeFunction.SimExtArg> extArgs;
  String extName;
algorithm
  _ := match f
    case SimCodeFunction.EXTERNAL_FUNCTION(extName = extName, funArgs = funArgs, extArgs = extArgs,
        outVars = outVars as {_}, extReturn = SimCodeFunction.SIMEXTARG())
      guard List.all(extArgs, externalArgIsInput)
      algorithm
        try
          ins := list(variableCType(v) for v in funArgs);
          outs := list(variableCType(v) for v in outVars);
        else
          return;
        end try;
        b := match (extName, ins, outs)
          case ("ModelicaStrings_length", {"const char*"}, {"int"}) then true;
          case ("ModelicaStrings_substring", {"const char*", "int", "int"}, {"const char*"}) then true;
          else listMember(extName, {"pow", "atan2", "sin", "cos", "tan", "asin", "acos", "atan", "sinh",
            "cosh", "tanh", "exp", "log", "log10", "cbrt", "expm1", "log1p", "exp2", "log2", "asinh", "acosh",
            "atanh", "hypot", "fmod", "sqrt", "fabs", "floor", "ceil", "abs", "div", "mod"}) and
            List.all(listAppend(ins, outs), isScalarCType);
        end match;
      then ();
    else ();
  end match;
end externalServedByOmc;

protected function isScalarCType
  input String cty;
  output Boolean b = cty == "int" or cty == "double";
end isScalarCType;

protected function variableCType
  "A scalar variable's C type; fails for an array or anything else."
  input SimCodeFunction.Variable v;
  output String cty;
protected
  DAE.Type ty;
algorithm
  SimCodeFunction.VARIABLE(ty = ty, instDims = {}) := v;
  (cty, false) := externalScalarType(ty);
end variableCType;

protected function externalArgIsInput
  input SimCodeFunction.SimExtArg arg;
  output Boolean b;
algorithm
  b := match arg
    case SimCodeFunction.SIMEXTARG() then arg.isInput;
    case SimCodeFunction.SIMEXTARGEXP() then true;
    else false;
  end match;
end externalArgIsInput;

protected function externalCSignature
  "The C parameter and return types of an external call, as the wasm-jit target
   declares them: an array, a record or an output passes by pointer, and FORTRAN
   77 passes everything by reference. Fails for a call it cannot make."
  input SimCodeFunction.Function f;
  output list<String> params = {};
  output String ret = "void";
protected
  Boolean fortran, isArray;
  String cty, language;
  Integer outputIndex;
  list<Integer> written = {};
  list<SimCodeFunction.Variable> funArgs, outVars, biVars;
  list<SimCodeFunction.SimExtArg> extArgs;
  SimCodeFunction.SimExtArg extReturn;
  DAE.Type ty;
algorithm
  SimCodeFunction.EXTERNAL_FUNCTION(funArgs = funArgs, outVars = outVars, biVars = biVars, extArgs = extArgs,
    extReturn = extReturn, language = language) := f;
  true := listMember(language, {"C", "BUILTIN", "FORTRAN 77"});
  true := List.all(funArgs, variablePasses) and List.all(outVars, variablePasses) and
          List.all(biVars, variablePasses);
  fortran := language == "FORTRAN 77";
  for arg in extArgs loop
    (cty, isArray, outputIndex) := match arg
      case SimCodeFunction.SIMEXTARGSIZE(outputIndex = outputIndex) then ("int", false, outputIndex);
      case SimCodeFunction.SIMEXTARG(type_ = ty, outputIndex = outputIndex)
        algorithm
          (cty, isArray) := externalScalarType(ty);
        then (cty, isArray, outputIndex);
      case SimCodeFunction.SIMEXTARGEXP(type_ = ty)
        algorithm
          (cty, isArray) := externalScalarType(ty);
        then (cty, isArray, 0);
    end match;
    // Each output is written by one argument at most.
    if outputIndex > 0 then
      false := listMember(outputIndex, written);
      written := outputIndex :: written;
    end if;
    params := (if cty == "record" then "void" else cty) +
              (if outputIndex > 0 or fortran or isArray or cty == "record" then "*" else "") :: params;
  end for;
  params := listReverse(params);
  ret := match extReturn
    case SimCodeFunction.SIMNOEXTARG() then "void";
    case SimCodeFunction.SIMEXTARG(type_ = ty)
      algorithm
        (cty, false) := externalScalarType(ty);
      then cty;
  end match;
end externalCSignature;

protected function externalUnsupported
  "Why the wasm-jit target cannot call an external function."
  input SimCodeFunction.Function f;
  output String why;
protected
  String language;
  list<SimCodeFunction.Variable> funArgs, outVars, biVars;
algorithm
  SimCodeFunction.EXTERNAL_FUNCTION(funArgs = funArgs, outVars = outVars, biVars = biVars, language = language) := f;
  if not listMember(language, {"C", "BUILTIN", "FORTRAN 77"}) then
    why := "external language \"" + language + "\" is not supported";
  elseif not (List.all(funArgs, variablePasses) and List.all(outVars, variablePasses) and
              List.all(biVars, variablePasses)) then
    why := "a variable of the function has a type that cannot be marshalled";
  else
    why := "an argument or the result of the call cannot be marshalled";
  end if;
end externalUnsupported;

protected function elaborateFunctionCode
  "The SimCode of an external function and the functions it calls, as
   translateFunctions builds it. NONE() if the generated code calls the
   external function directly."
  input Absyn.Program program;
  input Absyn.Path path;
  output Option<SimCodeFunction.FunctionCode> fnCode;
protected
  NFFlatten.FunctionTree nfFunctions;
  AvlTreePathFunction.Tree functions;
  DAE.Function daeMainFunction;
  list<DAE.Function> dependencies, daeElements;
  list<DAE.Exp> literals;
  SimCodeFunction.Function mainFunction;
  list<SimCodeFunction.Function> fns;
  list<SimCodeFunction.RecordDeclaration> extraRecordDecls;
  list<String> includes, includeDirs, libs, libPaths;
  Absyn.Path name;
algorithm
  (_, nfFunctions) := CevalScriptBackend.runFrontEndWorkNF(path, relaxedFrontend = true);
  functions := NFConvertDAE.convertFunctionTree(nfFunctions);
  // The frontend does not collect a function it handles as builtin, e.g. one
  // that only calls sin.
  if not AvlTreePathFunction.hasKey(functions, path) then
    fnCode := NONE();
    return;
  end if;
  daeMainFunction := DAEUtil.getNamedFunction(path, functions);
  dependencies := list(f for f guard not referenceEq(f, daeMainFunction) in DAEUtil.getFunctionList(functions));
  (daeElements, literals) := SimCodeFunctionUtil.findLiterals(daeMainFunction::dependencies);
  (fns, extraRecordDecls, includes, includeDirs, libs, libPaths) := SimCodeFunctionUtil.elaborateFunctions(program, daeElements, {}, literals, {});
  fnCode := match fns
    case (mainFunction as SimCodeFunction.EXTERNAL_FUNCTION(name = name)) :: fns
      guard AbsynUtil.pathEqual(AbsynUtil.makeNotFullyQualified(name), path)
      then SOME(SimCodeFunction.FUNCTIONCODE(generateFunctionFileName(path), SOME(mainFunction), fns, literals, includes,
        SimCodeFunctionUtil.createMakefileParams(includeDirs, libs, libPaths, true), extraRecordDecls));
    else NONE();
  end match;
end elaborateFunctionCode;

protected function externalCFunctionPaths
  "The external \"C\" functions and the external object classes in a class,
   each with the functions to describe for it."
  input Absyn.Path path;
  input Absyn.Class cls;
  input output list<tuple<Absyn.Path, list<Absyn.Path>>> paths;
protected
  Option<String> lang;
  list<Absyn.ElementItem> elts;
algorithm
  if AbsynUtil.isFunctionRestriction(cls.restriction) then
    if not cls.partialPrefix then
      try
        Absyn.EXTERNAL(externalDecl = Absyn.EXTERNALDECL(lang = lang)) := AbsynUtil.getExternalDecl(cls);
        if Util.getOptionOrDefault(lang, "C") == "C" then
          paths := (path, {path}) :: paths;
        end if;
      else
      end try;
    end if;
    return;
  end if;
  elts := AbsynUtil.getElementItemsInClass(cls);
  if List.any(elts, isExternalObjectExtends) then
    paths := (path, {AbsynUtil.suffixPath(path, "constructor"), AbsynUtil.suffixPath(path, "destructor")}) :: paths;
    return;
  end if;
  for e in elts loop
    paths := match e
      local
        Absyn.Class c;
      case Absyn.ELEMENTITEM(element = Absyn.ELEMENT(specification = Absyn.CLASSDEF(class_ = c)))
        then externalCFunctionPaths(AbsynUtil.suffixPath(path, c.name), c, paths);
      else paths;
    end match;
  end for;
end externalCFunctionPaths;

protected function isExternalObjectExtends
  input Absyn.ElementItem e;
  output Boolean b;
algorithm
  b := match e
    case Absyn.ELEMENTITEM(element = Absyn.ELEMENT(specification = Absyn.EXTENDS(path = Absyn.IDENT("ExternalObject")))) then true;
    else false;
  end match;
end isExternalObjectExtends;

public function cevalCallFunction "This function evaluates CALL expressions, i.e. function calls.
  They are evaluated with the function interpreter."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input DAE.Exp inExp;
  input list<Values.Value> inValuesValueLst;
  input Boolean impl;
  input Absyn.Msg inMsg;
  input Integer numIter;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache,outValue) := matchcontinue (inCache, inEnv, inExp, inValuesValueLst, inMsg)
    local
      Values.Value newval;
      FCore.Graph env;
      Absyn.Path funcpath;
      list<DAE.Exp> expl;
      list<Values.Value> vallst, pubVallst, proVallst;
      Absyn.Msg msg;
      FCore.Cache cache;
      Absyn.Path complexName;
      list<DAE.Var> pubVarLst, proVarLst, varLst;
      list<String> pubVarNames, proVarNames, varNames;
      DAE.Type ty;

    // External functions that are "known" should be evaluated without compilation, e.g. all math functions
    case (cache, env, (DAE.CALL(path = funcpath)), vallst, msg)
      algorithm
        (cache,newval) := Ceval.cevalKnownExternalFuncs(cache,env, funcpath, vallst, msg);
      then
        (cache,newval);

    // This case prevents the constructor call of external objects of being evaluated
    case (cache, env, (DAE.CALL(path = funcpath)), _, msg)
      algorithm
        true := FGraph.isNotEmpty(env);
        cevalIsExternalObjectConstructor(cache,funcpath,env,msg);
      then
        fail();

    // Record constructors
    case(cache, env, (DAE.CALL(path = funcpath,attr = DAE.CALL_ATTR(ty = DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(complexName), varLst=varLst)))), pubVallst, msg)
      algorithm
        if Flags.isSet(Flags.DYN_LOAD) then
          Debug.traceln("CALL: record constructor: func: " + AbsynUtil.pathString(funcpath) + " type path: " + AbsynUtil.pathString(complexName));
        end if;
        true := AbsynUtil.pathEqual(funcpath,complexName);
        (pubVarLst,proVarLst) := List.splitOnTrue(varLst,Types.isPublicVar);
        expl := List.map1(proVarLst, Types.getBindingExp, funcpath);
        (cache,proVallst) := Ceval.cevalList(cache, env, expl, impl, msg, numIter);
        pubVarNames := List.map(pubVarLst,Expression.varName);
        proVarNames := List.map(proVarLst,Expression.varName);
        varNames := listAppend(pubVarNames, proVarNames);
        vallst := listAppend(pubVallst, proVallst);
        // fprintln(Flags.DYN_LOAD, "CALL: record constructor: [success] func: " + AbsynUtil.pathString(funcpath));
      then
        (cache,Values.RECORD(funcpath,vallst,varNames,-1));

    // evaluate non-partial and non-replaceable functions
    case (cache, env, DAE.CALL(path = funcpath, attr = DAE.CALL_ATTR(ty = ty, builtin = false)), _, msg)
      algorithm
        failure(cevalIsExternalObjectConstructor(cache, funcpath, env, msg));
        if Flags.isSet(Flags.DYN_LOAD) then
          Debug.traceln("CALL: try to evaluate function: " + AbsynUtil.pathString(funcpath));
        end if;

        false := Types.hasMetaArray(ty);
        (cache, newval) := cevalCallFunctionEvaluate(inCache,inEnv,inExp,inValuesValueLst,impl,inMsg);

        // Debug.fprintln(Flags.DYN_LOAD, "CALL: constant evaluation success: " + AbsynUtil.pathString(funcpath));
      then
        (cache, newval);

    // partial and replaceable functions should not be evaluated!
    case (cache, env, DAE.CALL(path = funcpath, attr = DAE.CALL_ATTR( builtin = false)), _, msg)
      algorithm
        failure(cevalIsExternalObjectConstructor(cache, funcpath, env, msg));
        false := isCompleteFunction(cache, env, funcpath);

        if Flags.isSet(Flags.DYN_LOAD) then
          Debug.traceln("CALL: constant evaluation failed (not complete function): " + AbsynUtil.pathString(funcpath));
        end if;
      then
        fail();
/*
    case (cache,env, DAE.CALL(path = funcpath, attr = DAE.CALL_ATTR(ty = ty, builtin = false)), _, _, msg as Absyn.MSG(info), _)
      algorithm
        failure(cevalIsExternalObjectConstructor(cache, funcpath, env, msg));
        true = isCompleteFunction(cache, env, funcpath);
        true = Types.hasMetaArray(ty);
        str = ExpressionBasics.printExpStr(inExp);
        Error.addSourceMessage(Error.FUNCTION_RETURNS_META_ARRAY, {str}, info);
      then fail();
*/
    else fail();

  end matchcontinue;
end cevalCallFunction;

protected

function cevalCallFunctionEvaluate
"This function evaluates CALL expressions, i.e. function calls.
  They are evaluated with the function interpreter."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input DAE.Exp inExp;
  input list<Values.Value> inValuesValueLst;
  input Boolean impl;
  input Absyn.Msg inMsg;
  output FCore.Cache outCache;
  output Values.Value outValue;
protected
  Integer numCheckpoints;
algorithm
  // Only add a stack overflow checkpoint for the top-most cevalCallFunctionEvaluate
  if isNone(getGlobalRoot(Global.stackoverFlowIndex)) then
    setGlobalRoot(Global.stackoverFlowIndex, SOME(1));
    numCheckpoints:=ErrorExt.getNumCheckpoints();
    try
      StackOverflow.clearStacktraceMessages();
      (outCache,outValue) := cevalCallFunctionEvaluate2(inCache,inEnv,inExp,inValuesValueLst,impl,inMsg);
    else
      setGlobalRoot(Global.stackoverFlowIndex, NONE());
      ErrorExt.rollbackNumCheckpoints(ErrorExt.getNumCheckpoints()-numCheckpoints);
      Error.addInternalError(StackOverflow.errorPrefix() + " when evaluating function call: "+ExpressionBasics.printExpStr(inExp)+"...\n"+stringDelimitList(StackOverflow.readableStacktraceMessages(), "\n"), match inMsg local SourceInfo info; case Absyn.MSG(info) then info; else sourceInfo(); end match);
      /* Do not fail or we can loop too much */
      StackOverflow.clearStacktraceMessages();
      outCache := inCache;
      outValue := Values.META_FAIL();
    end try annotation(__OpenModelica_stackOverflowCheckpoint=true);
    setGlobalRoot(Global.stackoverFlowIndex, NONE());
  else
    (outCache,outValue) := cevalCallFunctionEvaluate2(inCache,inEnv,inExp,inValuesValueLst,impl,inMsg);
  end if;
end cevalCallFunctionEvaluate;

function cevalCallFunctionEvaluate2
"This function evaluates CALL expressions, i.e. function calls.
  They are evaluated with the function interpreter."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input DAE.Exp inExp;
  input list<Values.Value> inValuesValueLst;
  input Boolean impl;
  input Absyn.Msg inMsg;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache,outValue) := matchcontinue (inCache, inEnv, inExp, inValuesValueLst, inMsg)
    local
      Values.Value newval;
      FCore.Graph env;
      Absyn.Path funcpath;
      list<Values.Value> vallst;
      Absyn.Msg msg;
      FCore.Cache cache;
      SCode.Element sc;
      DAE.Function func;

    // try function interpretation
    case (cache, env, DAE.CALL(path = funcpath, attr = DAE.CALL_ATTR(builtin = false)), vallst, msg)
      algorithm
        true := Flags.isSet(Flags.EVAL_FUNC);
        failure(cevalIsExternalObjectConstructor(cache, funcpath, env, msg));
        // bcall1(Flags.isSet(Flags.DYN_LOAD), print,"[dynload]: try constant evaluation: " + AbsynUtil.pathString(funcpath) + "\n");

        try
          func := FCore.getCachedInstFunc(cache, funcpath);
        else
          (cache,
           sc as SCode.CLASS(partialPrefix = SCode.NOT_PARTIAL()),
           env) := Lookup.lookupClass(cache, env, funcpath);
          isCevaluableFunction(sc);
          (cache, env, _) := InstFunction.implicitFunctionInstantiation(
            cache,
            env,
            InnerOuter.emptyInstHierarchy,
            DAE.NOMOD(),
            DAE.NOPRE(),
            sc,
            {});
          func := FCore.getCachedInstFunc(cache, funcpath);
        end try;

        (cache, newval) := CevalFunction.evaluate(cache, env, func, vallst);
        // bcall1(Flags.isSet(Flags.DYN_LOAD), print, "[dynload]: constant evaluation SUCCESS: " + AbsynUtil.pathString(funcpath) + "\n");
      then
        (cache, newval);

    case (_, _, (DAE.CALL(path = funcpath)), _, _)
      algorithm
        if Flags.isSet(Flags.DYN_LOAD) then
          print("[dynload]: FAILED to constant evaluate function: " + AbsynUtil.pathString(funcpath) + "\n");
        end if;
      then
        fail();

  end matchcontinue;
end cevalCallFunctionEvaluate2;

function cevalIsExternalObjectConstructor
  input FCore.Cache cache;
  input Absyn.Path funcpath;
  input FCore.Graph env;
  input Absyn.Msg msg;
protected
  Absyn.Path funcpath2;
  DAE.Type tp;
  Option<SourceInfo> info;
algorithm
  () := match(env, msg)
    case (FCore.EG(_), Absyn.NO_MSG()) then fail();
    case (_, Absyn.NO_MSG())
      algorithm
        (funcpath2, Absyn.IDENT("constructor")) := AbsynUtil.splitQualAndIdentPath(funcpath);
        info := if valueEq(msg, Absyn.NO_MSG()) then NONE() else SOME(Absyn.dummyInfo);
        (_, tp, _) := Lookup.lookupType(cache, env, funcpath2, info);
        Types.externalObjectConstructorType(tp);
      then
        ();
  end match;
end cevalIsExternalObjectConstructor;

protected function checkLibraryUsage
  input String inLibrary;
  input Absyn.Exp inExp;
  output Boolean isUsed;
algorithm
  isUsed := match inExp
    local
      String s;
      list<Absyn.Exp> exps;

    case Absyn.STRING(s) then stringEq(s, inLibrary);
    case Absyn.ARRAY(exps)
      then List.isMemberOnTrue(inLibrary, exps, checkLibraryUsage);
  end match;
end checkLibraryUsage;

function isCevaluableFunction
  "Checks if an element is a function or external function that can be evaluated
  by CevalFunction."
  input SCode.Element inElement;
algorithm
  () := match inElement
    local
      String fid;
      SCode.Mod mod;
      Absyn.Exp lib;

    //only some external functions.
    case SCode.CLASS(restriction = SCode.R_FUNCTION(SCode.FR_EXTERNAL_FUNCTION(_)),
      classDef = SCode.PARTS(externalDecl = SOME(SCode.EXTERNALDECL(
        funcName = SOME(fid),
        annotation_ = SOME(SCode.ANNOTATION(mod))))))
      algorithm
        SCode.MOD(binding = SOME(lib)) := Mod.getUnelabedSubMod(mod, "Library");
        true := checkLibraryUsage("Lapack", lib) or checkLibraryUsage("lapack", lib);
        isCevaluableFunction2(fid);
      then
        ();

    // All other functions can be evaluated.
    case SCode.CLASS(restriction = SCode.R_FUNCTION(_)) then ();

  end match;
end isCevaluableFunction;

function isCevaluableFunction2
  "Checks if a function name belongs to a known external function that we can
  constant evaluate."
  input String inFuncName;
algorithm
  () := match inFuncName
    local
      // Lapack functions.
      case "dgbsv" then ();
      case "dgeev" then ();
      case "dgegv" then ();
      case "dgels" then ();
      case "dgelsx" then ();
      case "dgelsy" then ();
      case "dgeqpf" then ();
      case "dgesv" then ();
      case "dgesvd" then ();
      case "dgetrf" then ();
      case "dgetri" then ();
      case "dgetrs" then ();
      case "dgglse" then ();
      case "dgtsv" then ();
      case "dorgqr" then ();
  end match;
end isCevaluableFunction2;

protected function dependencyString
  input tuple<String,list<String>> deps;
  output String str;
protected
  list<String> strs;
algorithm
  (str,strs) := deps;
  str := str + " (" + intString(listLength(strs)) + "): " + stringDelimitList(strs, ",");
end dependencyString;

protected function isChanged
  input tuple<String,list<String>> node;
  input HashSetString.HashSet hs;
  output Boolean b;
protected
  String str;
  list<String> strs;
algorithm
  (str,strs) := node;
  b := List.exist1(str::strs,BaseHashSet.has,hs);
  // print(str + ": " +  boolString(b) + "\n");
end isChanged;

protected function reloadClass
  input String filename;
  input String encoding;
protected
  Absyn.Program newp;
algorithm
  newp := Parser.parse(filename,encoding); /* Don't use the classloader since that can pull in entire directory structures. We only want to reload one single file. */
  newp := ProgramUtil.updateProgram(newp, SymbolTable.getAbsyn());
  SymbolTable.setAbsyn(newp);
end reloadClass;

public function translateFunctions "
  Entry point to translate Modelica/MetaModelica functions to C functions.
  Called from other places in the compiler."
  input Absyn.Program program;
  input String name;
  input list<DAE.Function> idaeElements;
  input list<String> inIncludes;
protected
  list<SimCodeFunction.Function> fns;
  list<String> includes, libs, libPaths, includeDirs;
  SimCodeFunction.MakefileParams makefileParams;
  SimCodeFunction.FunctionCode fnCode;
  list<SimCodeFunction.RecordDeclaration> extraRecordDecls;
  list<DAE.Exp> literals;
  list<DAE.Function> daeElements;
  Tpl.Text midCode;
  list<MidCode.Function> midfuncs;
algorithm
  setGlobalRoot(Global.optionSimCode, NONE());
  (daeElements,literals) := SimCodeFunctionUtil.findLiterals(idaeElements);
  (fns, extraRecordDecls, includes, includeDirs, libs, libPaths) := SimCodeFunctionUtil.elaborateFunctions(program, daeElements, {}, literals, inIncludes);
  makefileParams := SimCodeFunctionUtil.createMakefileParams(includeDirs, libs, libPaths, true);
  // remove OpenModelica.threadData.ThreadData
  fns := removeThreadDataFunction(fns, {});
  extraRecordDecls := removeThreadDataRecord(extraRecordDecls, {});
  fnCode := SimCodeFunction.FUNCTIONCODE(name, NONE(), fns, literals, includes, makefileParams, extraRecordDecls);
  SimCodeFunctionUtil.setTrivialRecords(extraRecordDecls);

  if Config.simCodeTarget() == "MidC" then
    Tpl.tplString(CodegenCFunctions.translateFunctionHeaderFiles, fnCode);
    midfuncs := DAEToMid.DAEFunctionsToMid(fns);
    midCode := Tpl.tplCallWithFailError(CodegenMidToC.genProgram, MidCode.PROGRAM(name, midfuncs));
    Tpl.textFileConvertLines(midCode, name + ".c");
  else
    Tpl.tplString(CodegenCFunctions.translateFunctions, fnCode);
  end if;
end translateFunctions;

protected function removeThreadDataRecord
"remove OpenModelica.threadData.ThreadData
 as is already defined in openmodelica.h"
  input list<SimCodeFunction.RecordDeclaration> inRecs;
  input list<SimCodeFunction.RecordDeclaration> inAcc;
  output list<SimCodeFunction.RecordDeclaration> outRecs;
algorithm
  outRecs := match inRecs
    local
      list<SimCodeFunction.RecordDeclaration> acc, rest;
      SimCodeFunction.RecordDeclaration r;

    case {} then listReverse(inAcc);

    case SimCodeFunction.RECORD_DECL_FULL(name = "OpenModelica_threadData_ThreadData")::rest
     algorithm
       acc := removeThreadDataRecord(rest, inAcc);
     then
       acc;

    case SimCodeFunction.RECORD_DECL_DEF(path = Absyn.QUALIFIED("OpenModelica",Absyn.QUALIFIED("threadData",Absyn.IDENT("ThreadData"))))::rest
     algorithm
       acc := removeThreadDataRecord(rest, inAcc);
     then
       acc;

    case r::rest
     algorithm
       acc := removeThreadDataRecord(rest, r::inAcc);
     then
       acc;

  end match;
end removeThreadDataRecord;

protected function removeThreadDataFunction
"remove OpenModelica.threadData.ThreadData
 as is already defined in openmodelica.h"
  input list<SimCodeFunction.Function> inFuncs;
  input list<SimCodeFunction.Function> inAcc;
  output list<SimCodeFunction.Function> outFuncs;
algorithm
  outFuncs := match inFuncs
    local
      list<SimCodeFunction.Function> acc, rest;
      SimCodeFunction.Function f;

    case {} then listReverse(inAcc);

    case SimCodeFunction.RECORD_CONSTRUCTOR(name = Absyn.FULLYQUALIFIED(Absyn.QUALIFIED("OpenModelica",Absyn.QUALIFIED("threadData",Absyn.IDENT("ThreadData")))))::rest
     algorithm
       acc := removeThreadDataFunction(rest, inAcc);
     then
       acc;

    case f::rest
     algorithm
       acc := removeThreadDataFunction(rest, f::inAcc);
     then
       acc;

  end match;
end removeThreadDataFunction;

protected function unZipEncryptedPackageAndCheckFile
  input String inWorkdir;
  input String filename;
  input Boolean skipUnzip;
  output Boolean success;
  output String outFilename;
protected
  String workdir, s1, s2, s3, filename_1, filename1, filename2, filename3, filename4, str, str1, str2, str3, str4;
algorithm
  success := false;
  outFilename := "";
  if (System.regularFileExists(filename)) then
    if (StringUtil.endsWith(filename, ".mol")) then
      workdir := if System.directoryExists(inWorkdir) then inWorkdir else System.pwd();
      if skipUnzip or Unzip.unzipAll(filename, workdir) then
        s1 := System.basename(filename);
        s2 := Util.removeLast4Char(s1);
        s3 := listGet(Util.stringSplitAtChar(s2," "),1);
        // possible .moc files to look for
        filename1 := workdir + "/" + s2 + "/package.moc";
        filename2 := workdir + "/" + s2 + "/" + s2 + ".moc";
        filename3 := workdir + "/" + s3 + "/package.moc";
        filename4 := workdir + "/" + s3 + "/" + s3 + ".moc";
        if System.regularFileExists(filename1) then
          filename_1 := filename1;
        elseif System.regularFileExists(filename2) then
          filename_1 := filename2;
        elseif System.regularFileExists(filename3) then
          filename_1 := filename3;
        else
          filename_1 := filename4;
        end if;
        // possible .mo files to look for
        str1 := workdir + "/" + s2 + "/package.mo";
        str2 := workdir + "/" + s2 + "/" + s2 + ".mo";
        str3 := workdir + "/" + s3 + "/package.mo";
        str4 := workdir + "/" + s3 + "/" + s3 + ".mo";
        if System.regularFileExists(str1) then
          str := str1;
        elseif System.regularFileExists(str2) then
          str := str2;
        elseif System.regularFileExists(str3) then
          str := str3;
        else
          str := str4;
        end if;
        // check if .mol contains .moc or .mo files
        filename_1 := if System.regularFileExists(filename_1) then filename_1 else str;
        if (System.regularFileExists(filename_1)) then
          success := true;
          outFilename := filename_1;
        else
          Error.addMessage(Error.PACKAGE_FILE_NOT_FOUND_ERROR, {filename1, filename2, filename3, filename4, str1, str2, str3, str4});
        end if;
      else
        Error.addMessage(Error.UNABLE_TO_UNZIP_FILE, {filename});
      end if;
    else
      Error.addMessage(Error.EXPECTED_ENCRYPTED_PACKAGE, {filename});
    end if;
  else
    Error.addMessage(Error.FILE_NOT_FOUND_ERROR, {filename});
  end if;
end unZipEncryptedPackageAndCheckFile;

function listClass
  input list<Values.Value> args;
  output Values.Value res;
protected
  String str, name;
  Absyn.Program p;
  SCode.Program scodeP;
  Absyn.Class absynClass;
  SCode.Element cl;
  Absyn.Path path, className;
  Boolean interface_only, short_only;
  constant SCodeDump.SCodeDumpOptions dumpOpt =
    SCodeDump.OPTIONS(true,false,true,true,true,true,true,true,true);
algorithm
  str := matchcontinue args
    // handle encryption
    case _
      algorithm
        // if AST contains encrypted class show nothing
        p := SymbolTable.getAbsyn();
        true := Interactive.astContainsEncryptedClass(p);
        Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
      then
        "";

    case {Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT("AllLoadedClasses"))),
          Values.BOOL(false), Values.BOOL(false), Values.ENUM_LITERAL(name=path)}
      then
        match AbsynUtil.pathLastIdent(path)
          case "Absyn" then Dump.unparseStr(SymbolTable.getAbsyn(), false);
          case "SCode" then SCodeDump.programStr(SymbolTable.getSCode());
          case "MetaModelicaInterface" then SCodeDump.programStr(SymbolTable.getSCode(), dumpOpt);
          case "Internal" then System.anyStringCode(SymbolTable.getAbsyn());
          else "";
        end match;

    case {Values.CODE(Absyn.C_TYPENAME(className)), Values.BOOL(interface_only),
          Values.BOOL(short_only), Values.ENUM_LITERAL(name=path)}
      algorithm
        false := valueEq(Absyn.IDENT("AllLoadedClasses"),className);
        p := SymbolTable.getAbsyn();
        scodeP := SymbolTable.getSCode();
        absynClass := ProgramUtil.getPathedClassInProgram(className, p);
        absynClass := if interface_only then AbsynUtil.getFunctionInterface(absynClass) else absynClass;
        absynClass := if short_only then AbsynUtil.getShortClass(absynClass) else absynClass;
        p := Absyn.PROGRAM({absynClass},Absyn.TOP());
        cl := FBuiltin.getElementWithPathCheckBuiltin(scodeP, className);
      then
        match AbsynUtil.pathLastIdent(path)
          case "Absyn" then Dump.unparseStr(p, false);
          case "SCode" then SCodeDump.unparseElementStr(cl);
          case "MetaModelicaInterface" then SCodeDump.unparseElementStr(cl, dumpOpt);
          case "Internal" then System.anyStringCode(p);
          else "";
        end match;

    else "";
  end matchcontinue;

  res := Values.STRING(str);
end listClass;

function listFile
  input list<Values.Value> args;
  output Values.Value res;
protected
  String str;
  Absyn.Path path, className;
  Boolean nested;
  Access access;
  Absyn.Class absynClass;
  Absyn.Restriction restriction;
algorithm
  str := matchcontinue args
    case {Values.CODE(Absyn.C_TYPENAME(className)), Values.BOOL(nested)}
      algorithm
        path := match className
          case Absyn.FULLYQUALIFIED() then className.path;
          else className;
        end match;
        // handle encryption
        access := Interactive.checkAccessAnnotationAndEncryption(path, SymbolTable.getAbsyn());
        absynClass as Absyn.CLASS(restriction=restriction, info=SOURCEINFO(fileName=str)) := ProgramUtil.getPathedClassInProgram(className, SymbolTable.getAbsyn());
        absynClass := if nested then absynClass else AbsynUtil.filterNestedClasses(absynClass);
        /* If the class has Access.packageText annotation or higher
         * If the class has Access.nonPackageText annotation or higher and class is not a package
         */
        if ((access >= Access.packageText) or ((access >= Access.nonPackageText) and not AbsynUtil.isPackageRestriction(restriction))) then
          str := Dump.unparseStr(Absyn.PROGRAM({absynClass}, match path case Absyn.IDENT() then Absyn.TOP(); else Absyn.WITHIN(AbsynUtil.stripLast(path)); end match), options=Dump.DUMPOPTIONS(str));
        else
          Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
          str := "";
        end if;
      then
        str;

    else "";
  end matchcontinue;

  res := Values.STRING(str);
end listFile;

function getClassNames
  input list<Values.Value> args;
  output Values.Value res;
protected
  Absyn.Path path;
  Boolean recursive, qualified, sort, builtin, protects, constants;
  Absyn.Program p;
  list<Absyn.Path> paths;
algorithm
  {Values.CODE(Absyn.C_TYPENAME(path)),
   Values.BOOL(recursive),
   Values.BOOL(qualified),
   Values.BOOL(sort),
   Values.BOOL(builtin),
   Values.BOOL(protects),
   Values.BOOL(constants)} := args;

  p := SymbolTable.getAbsyn();

  if builtin then
    p := ProgramUtil.updateProgram(p, FBuiltin.getInitialFunctions());
  end if;

  if AbsynUtil.pathEqual(path, Absyn.IDENT("AllLoadedClasses")) then
    if recursive then
      (_, paths) := ProgramUtil.getClassNamesRecursive(NONE(), p, protects, constants, {});
      paths := listReverseInPlace(paths);
    else
      paths := Interactive.getTopClassnames(p);
    end if;
  else
    if recursive then
      (_, paths) := ProgramUtil.getClassNamesRecursive(SOME(path), p, protects, constants, {});
      paths := listReverseInPlace(paths);
    else
      paths := Interactive.getClassnamesInPath(path, p, protects, constants);

      if qualified then
        paths := list(AbsynUtil.joinPaths(path, p) for p in paths);
      end if;
    end if;
  end if;

  if sort then
    paths := List.sort(paths, AbsynUtil.pathGe);
  end if;

  res := ValuesMake.makeCodeTypeNameArray(paths);
end getClassNames;

function checkSettings
  output Values.Value res;
protected
  list<String> vars;
  String omhome, omlib, omcpath, systemPath, omdev, os, touch_file, usercflags;
  String workdir, uname, senddata, gcc, gccVersion, confcmd;
  Boolean omcfound, touch_res, rm_res, gcc_res;
  list<Values.Value> vals;
algorithm
  vars := {"OPENMODELICAHOME",
           "OPENMODELICALIBRARY",
           "OMC_PATH",
           "SYSTEM_PATH",
           "OMDEV_PATH",
           "OMC_FOUND",
           "MODELICAUSERCFLAGS",
           "WORKING_DIRECTORY",
           "CREATE_FILE_WORKS",
           "REMOVE_FILE_WORKS",
           "OS",
           "SYSTEM_INFO",
           "RTLIBS",
           "C_COMPILER",
           "C_COMPILER_VERSION",
           "C_COMPILER_RESPONDING",
           "CONFIGURE_CMDLINE"};
  omhome := Settings.getInstallationDirectoryPath();
  omlib := Settings.getModelicaPath(Testsuite.isRunning());
  omcpath := omhome + "/bin/omc" + Autoconf.exeExt;
  systemPath := Util.makeValueOrDefault(System.readEnv,"PATH","");
  omdev := Util.makeValueOrDefault(System.readEnv,"OMDEV","");
  omcfound := System.regularFileExists(omcpath);
  os := Autoconf.os;
  touch_file := "omc.checksettings.create_file_test";
  usercflags := Util.makeValueOrDefault(System.readEnv,"MODELICAUSERCFLAGS","");
  workdir := System.pwd();
  touch_res := 0 == System.systemCall("touch " + touch_file, "");
  System.systemCall("uname -a", touch_file);
  uname := System.readFile(touch_file);
  rm_res := 0 == System.systemCall("rm " + touch_file, "");
  // _ = System.platform();
  senddata := Autoconf.ldflags_runtime;
  gcc := System.getCCompiler();
  System.systemCall("rm -f " + touch_file, "");
  gcc_res := 0 == System.systemCall(gcc + " --version", touch_file);
  gccVersion := System.readFile(touch_file);
  System.systemCall("rm -f " + touch_file, "");
  confcmd := Autoconf.configureCommandLine;
  vals := {Values.STRING(omhome),
           Values.STRING(omlib),
           Values.STRING(omcpath),
           Values.STRING(systemPath),
           Values.STRING(omdev),
           Values.BOOL(omcfound),
           Values.STRING(usercflags),
           Values.STRING(workdir),
           Values.BOOL(touch_res),
           Values.BOOL(rm_res),
           Values.STRING(os),
           Values.STRING(uname),
           Values.STRING(senddata),
           Values.STRING(gcc),
           Values.STRING(gccVersion),
           Values.BOOL(gcc_res),
           Values.STRING(confcmd)};

  res := Values.RECORD(Absyn.IDENT("OpenModelica.Scripting.CheckSettingsResult"), vals, vars, -1);
end checkSettings;


public function getImportedNames
  input Absyn.Class inClass;
  output list<Values.Value> outPublicImports;
  output list<Values.Value> outProtectedImports;
protected
  String ident;
  list<Absyn.Import> pub_imports_list , pro_imports_list;
algorithm
  (pub_imports_list , pro_imports_list) := getImportList(inClass);

  outPublicImports := {};
  for imp in pub_imports_list loop
     ident := AbsynUtil.pathFirstIdent(AbsynUtil.importPath(imp));
     if ident <> "MetaModelica" then
       outPublicImports := Values.STRING(ident)::outPublicImports;
     end if;
  end for;

  outProtectedImports := {};
  for imp in pro_imports_list loop
     ident := AbsynUtil.pathFirstIdent(AbsynUtil.importPath(imp));
     if ident <> "MetaModelica" then
       outProtectedImports := Values.STRING(ident)::outProtectedImports;
     end if;
  end for;
end getImportedNames;

public function getImportList
"Counts the number of Import sections in a class."
  input Absyn.Class inClass;
  input output list<Absyn.Import> pub_imports_list = {};
  input output list<Absyn.Import> pro_imports_list = {};
algorithm
  for part in AbsynUtil.getClassPartsInClass(inClass) loop
    (pub_imports_list, pro_imports_list) := getImportsInClassPart(part, pub_imports_list, pro_imports_list);
  end for;

  pub_imports_list := listReverseInPlace(pub_imports_list);
  pro_imports_list := listReverseInPlace(pro_imports_list);
end getImportList;

protected function getImportsInClassPart
  input Absyn.ClassPart part;
  input output list<Absyn.Import> pub_imports_list;
  input output list<Absyn.Import> pro_imports_list;
algorithm
  () := match part
    case Absyn.PUBLIC()
      algorithm
        for elem in part.contents loop
          pub_imports_list := getImportsInElementItem(elem, pub_imports_list);
        end for;
      then
        ();

    case Absyn.PROTECTED()
      algorithm
        for elem in part.contents loop
          pro_imports_list := getImportsInElementItem(elem, pro_imports_list);
        end for;
      then
        ();

    else ();
  end match;
end getImportsInClassPart;

protected function getImportsInElementItem
  "Helper function to getImportCount"
  input Absyn.ElementItem item;
  input output list<Absyn.Import> imports_list;
algorithm
  () := match item
    local
      Absyn.Import import_;

    case Absyn.ELEMENTITEM(element = Absyn.ELEMENT(specification = Absyn.IMPORT(import_ = import_)))
      algorithm
        imports_list := import_::imports_list;
      then
        ();

    else ();
  end match;
end getImportsInElementItem;

annotation(__OpenModelica_Interface="backend_main");
end CevalScript;
