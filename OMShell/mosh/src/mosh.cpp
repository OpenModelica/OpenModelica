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

#include <cstdlib>
#include <fstream>
#include <iostream>
#include <cstdio>
#include <sstream>

#include <readline/readline.h>
#include <readline/history.h>

#include <stdio.h>
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/stat.h>


#include <sys/param.h> /* MAXPATHLEN */
#include "options.h"
#include "omcinteractiveenvironment.h"
#include "simulation/socket.h"

#if defined(__MINGW32__) || defined(_MSC_VER)
#else
#include <wordexp.h>
#endif

/* Local functios */
void doOMCCommunication(const std::string *);


/* Global variables */

const char* historyfile = NULL;
int maxhistoryfileentries = 3000;

/* Main function, handles options: -noserv -corba
   and calls appropriate function. */
static int moshMain(int argc, char *argv[])
{
  MMC_INIT();
#if defined(__MINGW32__) || defined(_MSC_VER)
  historyfile = "mosh_history";
#else
  wordexp_t p;
  char **w;
  wordexp("~/.mosh_history",&p,0);
  if (p.we_wordc == 1) {
    w = p.we_wordv;
    historyfile = strdup(w[0]);
  } else {
    historyfile = "mosh_history";
  }
  wordfree(&p);
#endif

  const char* dateStr = __DATE__; // "Mmm dd yyyy", so dateStr+7 = "yyyy"

  const std::string *scriptname = getFlagValue("f",argc,argv);
  if(!scriptname) {
    std::cout << "OMShell "
         << "Copyright 1997-" << dateStr+7 << ", Open Source Modelica Consortium (OSMC)" << std::endl
         << "Distributed under OSMC-PL and AGPL3, see www.openmodelica.org" << std::endl << std::endl
         << "To get help on using OMShell and OpenModelica, type \"help()\" and press enter" << std::endl;
  }
  doOMCCommunication(scriptname);

  delete scriptname;
  return EXIT_SUCCESS;
}

void doOMCCommunication(const std::string *scriptname)
{
  OmcInteractiveEnvironment *env = OmcInteractiveEnvironment::getInstance();
  env->evalExpression("setCommandLineOptions(\"+d=shortOutput\")");
  std::string cmdLine = env->getResult();
  std::cout << "Set shortOutput flag: " << cmdLine.c_str() << std::endl;

  if (scriptname) { // Execute script and output return value
    std::cout << "executing <" << scriptname << ">" << std::endl;
    std::string cmd = "runScript(\"" + *scriptname + "\")";
    env->evalExpression(cmd);
    std::string res = env->getResult();
    std::cout << res << std::endl;
    return;
  }

  // initialize history usage
  using_history();

  // Read the history file
  read_history(historyfile);

  bool done=false;
  while (!done) {
    char* line = readline(">>> ");
    if ( line == 0 || strncmp(line,"quit()",6) == 0 ) {
      done = true;
      if (line == 0)  { line = strdup("quit()"); }
    }
    if (strcmp(line,"\n")!=0 && strcmp(line,"") != 0) {
      if (!done) add_history(line);
      env->evalExpression(line);
      std::string res = env->getResult();
      std::cout << res;
      std::string error = env->getError();
      if (error.size() > 3) {
        std::cout << error;
      }
    }
    free(line);
  }
  // write history file
  write_history(historyfile);
  history_truncate_file(historyfile, maxhistoryfileentries);
}

int main(int argc, char *argv[])
{
  return omc_launch(argc, argv, moshMain);
}
