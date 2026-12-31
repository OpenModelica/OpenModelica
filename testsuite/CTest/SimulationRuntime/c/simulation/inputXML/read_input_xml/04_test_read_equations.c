#include <stdio.h>
#include <string.h>

#include "model_help.h"
#include "omc_error.h"
#include "omc_gc.h"
#include "omc_init.h"
#include "omc_str_utils.h"
#include "simulation_info_json.h"

static int failed = 0;

#define CHECK(cond) do { \
    if (!(cond)) { \
      fprintf(stderr, "Test failed: %s:%d: %s\n", __FILE__, __LINE__, #cond); \
      failed = 1; \
    } \
  } while (0)

static MODEL_DATA_XML modelInfo(const char *directory, const char *name, long nEquations, long nFunctions)
{
  MODEL_DATA_XML xml = {.nEquations = nEquations, .nFunctions = nFunctions};
  xml.fileName = omc_asprintf("%s/%s_init.bin", directory, name);
  return xml;
}

static void testEquations(const char *directory)
{
  MODEL_DATA_XML xml = modelInfo(directory, "04_Equations", 4, 2);
  EQUATION_INFO eq = modelInfoGetEquation(&xml, 1);
  CHECK(eq.id == 1 && eq.section == EQUATION_SECTION_INITIAL && eq.numVar == 1);
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 1, 0), "x"));

  /* not in the file */
  eq = modelInfoGetEquation(&xml, 2);
  CHECK(eq.id == 2 && eq.section == EQUATION_SECTION_UNKNOWN && eq.numVar == 0);

  eq = modelInfoGetEquation(&xml, 3);
  CHECK(eq.id == 3 && eq.section == EQUATION_SECTION_REGULAR && eq.numVar == 3);
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 3, 0), "y"));
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 3, 1), "$START.y"));
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 3, 2), "x"));
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 3, 3), ""));

  CHECK(!strcmp(modelInfoGetFunction(&xml, 0).name, "f"));
  CHECK(!strcmp(modelInfoGetFunction(&xml, 1).name, "P.g"));
  modelInfoDeinit(&xml);
}

static void testProfileBlocks(const char *directory, int measureTime, long nBlocks)
{
  MODEL_DATA_XML xml = modelInfo(directory, "04_Equations", 4, 2);
  measure_time_flag = measureTime;
  modelInfoInit(&xml);
  CHECK(xml.nProfileBlocks == nBlocks);
  CHECK(modelInfoGetEquation(&xml, 3).profileBlockIndex == nBlocks - 1);
  measure_time_flag = 0;
  modelInfoDeinit(&xml);
}

/* The lookups give the dummy equation. */
static void testNoEquations(const char *directory, const char *name)
{
  MODEL_DATA_XML xml = modelInfo(directory, name, 2, 0);
  CHECK(modelInfoGetEquation(&xml, 1).id == -1);
  CHECK(!strcmp(modelInfoGetEquationVar(&xml, 1, 0), ""));
  CHECK(xml.nProfileBlocks == 0);
  modelInfoDeinit(&xml);
}

int main(int argc, char *argv[])
{
  if (argc != 2)
  {
    printf("Wrong number of arguments!\n");
    printf("First argument has to be path to resources\n");
    return 1;
  }

  initDumpSystem();
  OMC_INIT(0);

  testEquations(argv[1]);
  testProfileBlocks(argv[1], 1, 1);
  testProfileBlocks(argv[1], 2, 4);
  testNoEquations(argv[1], "01_RealArrayVariable");
  testNoEquations(argv[1], "05_BrokenEquations");
  testNoEquations(argv[1], "missing");

  printf(failed ? "Some tests failed!\n" : "All tests passed!\n");
  return failed;
}
