/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC), c/o Linköpings
 * universitet, Department of Computer and Information Science, SE-58183 Linköping, Sweden. All rights
 * reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF THE BSD NEW LICENSE OR THE
 * AGPL VERSION 3 LICENSE OR THE OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8. ANY
 * USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES RECIPIENT'S
 * ACCEPTANCE OF THE BSD NEW LICENSE OR THE OSMC PUBLIC LICENSE OR THE AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium) Public License
 * (OSMC-PL) are obtained from OSMC, either from the above address, from the URLs:
 * http://www.openmodelica.org or https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica, and in the OpenModelica distribution. GNU
 * AGPL version 3 is obtained from: https://www.gnu.org/licenses/licenses.html#GPL. The BSD NEW
 * License is obtained from: http://www.opensource.org/licenses/BSD-3-Clause.
 *
 * This program is distributed WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY
 * SET FORTH IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF
 * OSMC-PL.
 *
 */

/*
 Mahder.Gebremedhin@liu.se  2020-10-12
*/

#include <algorithm>
#include <cstring>
#include <fstream>
#include <iostream>
#include <set>
#include <string>
#include <utility>
#include <vector>

#if defined(_WIN32)
#define NOMINMAX
#include <windows.h>
#elif defined(__APPLE__)
#include <sys/sysctl.h>
#endif

#include <tbb/task_arena.h>

#include "om_pm_interface.hpp"
#include "om_pm_model.hpp"

namespace {

/*! The number of physical cores of the machine, 0 if it is not known. */
size_t physical_cores() {
#if defined(_WIN32)
    DWORD length = 0;
    GetLogicalProcessorInformationEx(RelationProcessorCore, NULL, &length);
    std::vector<char> buffer(length);
    if (length == 0 || !GetLogicalProcessorInformationEx(
                           RelationProcessorCore, (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)buffer.data(), &length)) {
        return 0;
    }
    size_t cores = 0;
    for (DWORD offset = 0; offset < length; ++cores) {
        offset += ((PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(buffer.data() + offset))->Size;
    }
    return cores;
#elif defined(__APPLE__)
    int    cores = 0;
    size_t size = sizeof(cores);
    return sysctlbyname("hw.physicalcpu", &cores, &size, NULL, 0) == 0 && cores > 0 ? cores : 0;
#else
    /* The threads of one core have the same package and core id. */
    std::set<std::pair<long, long>> cores;
    for (int cpu = 0;; ++cpu) {
        const std::string topology = "/sys/devices/system/cpu/cpu" + std::to_string(cpu) + "/topology/";
        std::ifstream     package_file(topology + "physical_package_id"), core_file(topology + "core_id");
        long              package, core;
        if (!(package_file >> package) || !(core_file >> core)) {
            /* A CPU that is offline has no topology. */
            if (!std::ifstream("/sys/devices/system/cpu/cpu" + std::to_string(cpu) + "/uevent")) {
                break;
            }
            continue;
        }
        cores.insert(std::make_pair(package, core));
    }
    return cores.size();
#endif
}

} // namespace

extern "C" {

using namespace openmodelica::parmodelica;
typedef Equation::FunctionType FunctionType;

PMTimer seq_ode_timer;

void* PM_Model_create(const char* model_name, DATA* data, threadData_t* threadData, size_t in_max_num_threads) {

    /* The default is one thread for each physical core that the process can use. */
    size_t max_num_threads = in_max_num_threads;
    if (max_num_threads == 0) {
        const size_t cores = physical_cores();
        max_num_threads = (size_t)tbb::this_task_arena::max_concurrency();
        if (cores > 0) {
            max_num_threads = std::min(max_num_threads, cores);
        }
    }

    OMModel* pm_om_model = new OMModel(model_name, max_num_threads);
    pm_om_model->data = data;
    pm_om_model->threadData = threadData;

    return pm_om_model;
}

void PM_Model_load_ODE_system(void* v_model, FunctionType* ode_system_funcs) {

    OMModel& model = *(static_cast<OMModel*>(v_model));
    model.ode_system_funcs = ode_system_funcs;
    model.load_ODE_system();
}

void PM_evaluate_ODE_system(void* v_model) {

    OMModel& model = *(static_cast<OMModel*>(v_model));
    Equation::begin_evaluation(model.data, model.threadData, model.max_num_threads);
    model.ODE_scheduler->execute();
    Equation::end_evaluation(model.threadData);

    // pm_om_model.ODE_scheduler.execution_timer.start_timer();
    // for(int i = 0; i < size; ++i)
    // functionODE_systems[i](data, threadData);
    // pm_om_model.ODE_scheduler.execution_timer.stop_timer();
}

void seq_ode_timer_start() {
    seq_ode_timer.start_timer();
}

void seq_ode_timer_stop() {
    seq_ode_timer.stop_timer();
}

void seq_ode_timer_reset() {
    seq_ode_timer.reset_timer();
}

void seq_ode_timer_get_elapsed_time2() {
    std::cerr << seq_ode_timer.get_elapsed_time();
}

double seq_ode_timer_get_elapsed_time() {
    return seq_ode_timer.get_elapsed_time();
}

void dump_times(void* v_model) {
    OMModel& model = *(static_cast<OMModel*>(v_model));

    TaskGraphScheduler& sched = *model.ODE_scheduler;

    utility::log("") << "Using " << parmod_config().scheduler << " scheduler" << std::endl;
    utility::log("") << "Nr.of threads " << model.max_num_threads << std::endl;
    utility::log("") << "Nr.of ODE evaluations: " << sched.get_total_evaluations() << std::endl;
    utility::log("") << "Nr.of profiling ODE Evaluations: " << sched.get_sequential_evaluations() << std::endl;
    const double ode_time = sched.get_execution_time();
    const int    par_evals = sched.get_parallel_evaluations();
    utility::log("") << "Total ODE evaluation time : " << ode_time << std::endl;
    utility::log("") << "Avg. ODE evaluation time : " << (par_evals ? ode_time / par_evals : 0.0) << std::endl;
    utility::log("") << "Total ODE loading time: " << model.load_system_timer.get_elapsed_time() << std::endl;
    utility::log("") << "Total ODE Clustering time: " << sched.get_clustering_time() << std::endl;
}

} // extern "C"
