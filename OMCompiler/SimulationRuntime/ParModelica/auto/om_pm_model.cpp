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

// We need this to get the flag/option values passed to a simulation executable.
#include "simulation/options.h"
#include "simulation/simulation_info_json.h"
#include "util/omc_error.h"
#include "util/omc_init.h"

#include "om_pm_model.hpp"

#include <algorithm>
#include <atomic>
#include <csetjmp>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <thread>
#include <unordered_map>
#include <vector>
// #include <pugixml.hpp>

#include "json.hpp"

namespace openmodelica { namespace parmodelica {

Equation::Equation() : TaskNode() {
    index = -1;
    function_system = NULL;
    data = NULL;
    threadData = NULL;
}

void Equation::update_wholes() {
    lhs_wholes.clear();
    rhs_wholes.clear();
    for (const std::string& def : lhs)
        utility::insert_enclosing_variables(def, lhs_wholes);
    for (const std::string& use : rhs)
        utility::insert_enclosing_variables(use, rhs_wholes);
}

bool Equation::depends_on(const TaskNode& other_b) const {

    const Equation& other = static_cast<const Equation&>(other_b);

    bool found_dep = false;

    // True dependency. A record or an array can be defined as a whole and read
    // by part (r := f(x) and y = r.a), or the other way around.
    found_dep = utility::sets_intersect(this->rhs, other.lhs) || utility::sets_intersect(this->rhs_wholes, other.lhs) ||
                utility::sets_intersect(this->rhs, other.lhs_wholes);
    // Anti-dependency
    // if (!found_dep) {
    //     found_dep = utility::has_intersection(this->lhs.begin(), this->lhs.end(), other.rhs.begin(), other.rhs.end());
    //     if (found_dep)
    //         std::cout << "found anti-dep" << this->index << " and " << other.index << std::endl;
    // }
    // // output-dependency
    // if (!found_dep) {
    //     found_dep = utility::has_intersection(this->lhs.begin(), this->lhs.end(), other.lhs.begin(), other.lhs.end());
    //     if (found_dep)
    //         std::cout << "found output-dep" << this->index << " and " << other.index << std::endl;
    // }

    return found_dep;
}

void Equation::execute() {
    function_system[task_id](data, threadData);
}

namespace {

/* The evaluation that is running: one model per executable. */
errorStage        evaluation_error_stage = ERROR_UNKOWN;
std::atomic<bool> evaluation_failed(false);
std::atomic<bool> evaluation_raised(false);

/* The solve flags of the thread that asked for the evaluation, as they were
   when it started. Every cluster starts from them. */
modelica_boolean evaluation_solve_continuous = 0;
modelica_boolean evaluation_no_throw_div_zero = 0;

/* workerSolveFlags: slot 0 is for the thread that asked for the evaluation,
   while it runs. */
const int        evaluating_thread_flags = 1;
int              worker_flags_count = 0;
std::atomic<int> next_worker_flags(evaluating_thread_flags + 1);

/*! The threadData of the calling thread. The thread that asked for the
    evaluation has the simulation's, every other one gets its own: the jump
    buffers and the error state belong to one thread, and a threadData that all
    threads write to costs more than the tasks themselves. */
threadData_t* thread_data_of_this_thread(threadData_t* main_thread_data) {
    static thread_local threadData_t* own = NULL;
    if (own) {
        return own;
    }
    if (pthread_getspecific(mmc_thread_data_key) == main_thread_data) {
        own = main_thread_data;
        return own;
    }
    /* One per worker thread, alive until the process ends. */
    own = static_cast<threadData_t*>(calloc(1, sizeof(threadData_t)));
    /* External functions reach the data of the run through these. */
    own->simulationData = main_thread_data->simulationData;
    own->fmiComponent = main_thread_data->fmiComponent;
    own->uriLookup = main_thread_data->uriLookup;
    /* TBB can start more threads than are asked for: the ones that find no slot
       share the flags of SIMULATION_INFO. */
    const int flags = next_worker_flags.fetch_add(1);
    own->solveFlagsIndex = flags <= worker_flags_count ? flags : 0;
#if defined(OM_HAVE_PTHREADS)
    pthread_setspecific(mmc_thread_data_key, own);
#endif
    return own;
}

} // namespace

void Equation::execute_tasks(Equation* tasks, size_t count) {
    if (count == 0) {
        return;
    }
    /* As the sequential evaluation, which ends at the first error. */
    if (evaluation_failed.load(std::memory_order_relaxed) || evaluation_raised.load(std::memory_order_relaxed)) {
        return;
    }

    threadData_t* const main_thread_data = tasks[0].threadData;
    threadData_t* const td = thread_data_of_this_thread(main_thread_data);

    /* An error must not leave through the frames of the scheduler, and a worker
       has nowhere to jump to: land here and let the evaluation report it. */
    jmp_buf           here;
    jmp_buf* const    old_simulation = td->simulationJumpBuffer;
    jmp_buf* const    old_global = td->globalJumpBuffer;
    jmp_buf* const    old_mmc = td->mmc_jumper;
    const errorStage  old_stage = td->currentErrorStage;
    td->simulationJumpBuffer = &here;
    td->globalJumpBuffer = &here;
    td->mmc_jumper = &here;
    td->currentErrorStage = evaluation_error_stage;
    *omc_solveContinuous(tasks[0].data, td) = evaluation_solve_continuous;
    *omc_noThrowDivZero(tasks[0].data, td) = evaluation_no_throw_div_zero;

    if (setjmp(here) == 0) {
        for (size_t i = 0; i < count && td->errorState == 0; ++i) {
            tasks[i].function_system[tasks[i].task_id](tasks[i].data, td);
        }
    } else {
        evaluation_failed.store(true, std::memory_order_relaxed);
    }

    td->simulationJumpBuffer = old_simulation;
    td->globalJumpBuffer = old_global;
    td->mmc_jumper = old_mmc;
    td->currentErrorStage = old_stage;

    if (td->errorState != 0) {
        /* A raised error is returned: hand it to the evaluating thread. */
        if (td != main_thread_data) {
            td->errorState = 0;
        }
        evaluation_raised.store(true, std::memory_order_relaxed);
    }
}

void Equation::begin_evaluation(DATA* data, threadData_t* threadData, size_t max_num_threads) {
    SIMULATION_INFO* info = data->simulationInfo;
    if (!info->workerSolveFlags) {
        worker_flags_count = 2 * std::max<size_t>(max_num_threads, std::thread::hardware_concurrency());
        info->workerSolveFlags = static_cast<SOLVE_FLAGS*>(calloc(worker_flags_count, sizeof(SOLVE_FLAGS)));
    }
    evaluation_solve_continuous = info->solveContinuous;
    evaluation_no_throw_div_zero = info->noThrowDivZero;
    /* Its own solves must not write to what the other threads read. */
    threadData->solveFlagsIndex = evaluating_thread_flags;
    *omc_solveContinuous(data, threadData) = evaluation_solve_continuous;
    *omc_noThrowDivZero(data, threadData) = evaluation_no_throw_div_zero;

    /* The information about the equations is read when the first message
       needs it. That would be in a task, and in several tasks at once. */
    static bool equation_info_read = false;
    if (!equation_info_read) {
        modelInfoGetEquation(&data->modelData->modelDataXml, 0);
        equation_info_read = true;
    }
    evaluation_error_stage = threadData->currentErrorStage;
}

void Equation::end_evaluation(threadData_t* threadData) {
    threadData->solveFlagsIndex = 0;
    if (evaluation_raised.load(std::memory_order_relaxed)) {
        evaluation_raised.store(false, std::memory_order_relaxed);
        threadData->errorState = 1;
    }
    if (evaluation_failed.load(std::memory_order_relaxed)) {
        evaluation_failed.store(false, std::memory_order_relaxed);
        /* The message was given where the error happened. */
        omc_throw_again(threadData);
    }
}

std::unique_ptr<TaskGraphScheduler> make_parmod_scheduler(TaskSystem_v2<Equation>& sys, size_t max_num_threads) {
    if (parmod_config().scheduler == "level")
        return std::unique_ptr<TaskGraphScheduler>(new StepLevels<Equation>(sys, max_num_threads));
    return std::unique_ptr<TaskGraphScheduler>(new ClusterDynamicScheduler<Equation>(sys, max_num_threads));
}

OMModel::OMModel(const std::string& in_name, size_t mnt)
    : name(in_name)
    , max_num_threads(mnt)
    , tbb_system(tbb::global_control::max_allowed_parallelism, mnt)
    , INI_system(name, mnt)
    , INI_scheduler(make_parmod_scheduler(INI_system, mnt))
    , DAE_system(name, mnt)
    , DAE_scheduler(make_parmod_scheduler(DAE_system, mnt))
    , ODE_system(name, mnt)
    , ODE_scheduler(make_parmod_scheduler(ODE_system, mnt))
    , ALG_system(name, mnt)
    , ALG_scheduler(make_parmod_scheduler(ALG_system, mnt)) {
    intialized = false;
}

void OMModel::load_ODE_system() {

    if (intialized)
        return;

    load_system_timer.start_timer();
    load_from_json(ODE_system, "ode-equations", ode_system_funcs);
    load_system_timer.stop_timer();
    // ODE_system.construct_graph();
    // ODE_scheduler.set_up_executor(ode_system_funcs, data);
    // ODE_scheduler.schedule(4);

    intialized = true;
}

inline void check_tag(int index, const std::string& tag) {
    if (tag == "dummy" || tag == "assign" || tag == "residual" || tag == "tornsystem" || tag == "system" ||
        tag == "algorithm")
        return;
    else {
        utility::eq_index_fatal(index, "with unknown tag : " + tag);
    }
}

inline void check_container_dispaly(int index, const std::string& disp) {
    if (disp == "linear" || disp == "non-linear")
        return;
    else {
        utility::eq_index_fatal(index, "container with unknown disp : " + disp);
    }
}

void load_simple_assign(Equation& current_node, const nlohmann::json& json_eq) {

    if (json_eq["defines"].size() != 1) {
        utility::eq_index_fatal(current_node.index, "Assign with more than one define!");
    }

    current_node.lhs.insert(json_eq["defines"].front().get<std::string>());

    for (auto use : json_eq["uses"]) {
        current_node.rhs.insert(use.get<std::string>());
    }
}

void load_algorithm(Equation& current_node, const nlohmann::json& json_eq) {

    for (auto def : json_eq["defines"]) {
        current_node.lhs.insert(def.get<std::string>());
    }

    for (auto use : json_eq["uses"]) {
        current_node.rhs.insert(use.get<std::string>());
    }
}

void load_simple_assign_check_local_define(Equation& current_node, const nlohmann::json& int_eq) {

    if (int_eq["defines"].size() != 1) {
        utility::eq_index_error(current_node.index, "Assign with more than one define!");
    }

    current_node.lhs.insert(int_eq["defines"].front().get<std::string>());

    for (auto& use : int_eq["uses"]) {
        auto var_s = use.get<std::string>();
        utility::indexed_dlog(current_node.index, "Checking if " + var_s + " is defined locally");
        auto local_defined = current_node.lhs.find(var_s) != current_node.lhs.end();

        // Disable me and see if graphs look different.
        if (!local_defined) {
            current_node.rhs.insert(use.get<std::string>());
            utility::indexed_dlog(current_node.index, ": added uses: " + use.get<std::string>() + " : due to " +
                                                          std::to_string(int_eq["eqIndex"].get<int>()));
        }
        else {
            utility::indexed_dlog(current_node.index,
                                  ": skiped uses: " + use.get<std::string>() + " : due to local define");
        }
    }
}

// An algorithm inside a system defines several variables, all local to the system.
void load_algorithm_check_local_define(Equation& current_node, const nlohmann::json& int_eq) {

    for (auto& def : int_eq["defines"]) {
        current_node.lhs.insert(def.get<std::string>());
    }

    for (auto& use : int_eq["uses"]) {
        auto var_s = use.get<std::string>();
        if (current_node.lhs.find(var_s) == current_node.lhs.end()) {
            current_node.rhs.insert(var_s);
        }
    }
}

void load_simple_residual(Equation& current_node, const nlohmann::json& json_eq) {
    for (auto use : json_eq["uses"]) {
        current_node.rhs.insert(use.get<std::string>());
    }
}

void load_linear_system(Equation& current_node, const nlohmann::json& json_eq) {

    for (auto& def : json_eq["defines"]) {
        current_node.lhs.insert(def.get<std::string>());
        utility::indexed_dlog(current_node.index, ": added own defines: " + def.get<std::string>());
    }

    // What the matrix and the right hand side of a linear system read.
    if (json_eq.contains("uses")) {
        for (auto& use : json_eq["uses"]) {
            auto var_s = use.get<std::string>();
            if (current_node.lhs.find(var_s) == current_node.lhs.end()) {
                current_node.rhs.insert(var_s);
            }
        }
    }

    for (auto& int_eq : json_eq["internal-equations"]) {

        int                i_index = int_eq["eqIndex"];
        const std::string& i_tag = int_eq["tag"];

        if (i_tag == "assign") {
            load_simple_assign_check_local_define(current_node, int_eq);
        }

        else if (i_tag == "torn") {
            load_simple_assign_check_local_define(current_node, int_eq);
        }

        else if (i_tag == "residual") {
            load_simple_residual(current_node, int_eq);
        }

        else if (i_tag == "algorithm") {
            load_algorithm_check_local_define(current_node, int_eq);
        }

        else {
            utility::eq_index_fatal(i_index, "Internal Equation type not yet handled: " + i_tag);
        }
    }

    utility::indexed_dlog(current_node.index, "Total number of defines: " + std::to_string(current_node.lhs.size()));
    utility::indexed_dlog(current_node.index, "Total number of uses: " + std::to_string(current_node.rhs.size()));
}

void load_system_of_equations(Equation& current_node, const nlohmann::json& json_eq) {
    const std::string& display = json_eq["display"];
    const std::string& tag = json_eq["tag"];

    if (display == "linear") {
        load_linear_system(current_node, json_eq);
    }
    else if (display == "non-linear") {
        load_linear_system(current_node, json_eq);
    }
    else {
        utility::eq_index_fatal(current_node.index,
                                "System (" + tag + ") Equation display not yet handled: " + display);
    }
}

void load_equation(Equation& current_node, const nlohmann::json& json_eq) {
    const std::string& tag = json_eq["tag"];

    if (tag == "assign") {
        load_simple_assign(current_node, json_eq);
        return;
    }

    else if (tag == "residual") {
        load_simple_residual(current_node, json_eq);
        return;
    }

    else if (tag == "algorithm") {
        load_algorithm(current_node, json_eq);
        return;
    }

    else if (tag == "tornsystem" || tag == "system") {
        load_system_of_equations(current_node, json_eq);
        return;
    }

    else {
        utility::eq_index_fatal(current_node.index, "Equation type not yet handled: " + tag);
    }
}

void OMModel::load_from_json(TaskSystemT& task_system, const std::string& eq_to_read, FunctionType* function_system) {
    std::string json_file = this->name + "_ode.json";

    if (omc_flag[FLAG_INPUT_PATH]) {
      json_file = std::string(omc_flagValue[FLAG_INPUT_PATH]) + "/" + json_file;
    }

    // utility::log("") << "Loading " << json_file << std::endl;

    std::ifstream  f_s(json_file);
    if (!f_s.is_open()) {
        utility::error("Fatal") << "Could not open dependency json file '" << json_file << "'. Please make sure the file is generated in the correct place and is readable." << std::endl;
    }


    nlohmann::json jmodel_info;

    f_s >> jmodel_info;

    // The tasks that define a variable, and the ones that define a part of it
    // (a record or an array): what Equation::depends_on tests, looked up by
    // name instead of comparing every pair of tasks. A task is named by its
    // position in node_ids here.
    typedef TaskSystemT::ClusterIdType                  ClusterIdType;
    std::unordered_map<std::string, std::vector<long>> definers;
    std::unordered_map<std::string, std::vector<long>> part_definers;
    std::vector<ClusterIdType>                         node_ids;
    std::vector<long>                                  parents;
    std::vector<ClusterIdType>                         parent_ids;

    long node_count = 0;
    for (auto& eq : jmodel_info[eq_to_read]) {

        int index = eq["eqIndex"];
        // skip the 'dummy' node in OpenModelica generated JSON file.
        if (index == 0) {
            continue;
        }

        if (eq["section"] != "regular") {
            utility::eq_index_fatal(index, "Unkown section!" + eq["section"].get<std::string>());
        }

        Equation current_node;
        current_node.index = index;
        // Copy the pointers to the needed info from the Model
        // to each equation node.
        current_node.data = this->data;
        current_node.threadData = this->threadData;
        current_node.function_system = function_system;

        load_equation(current_node, eq);
        current_node.update_wholes();

        parents.clear();
        for (const std::string& use : current_node.rhs) {
            utility::append_found(definers, use, parents);
            utility::append_found(part_definers, use, parents);
        }
        for (const std::string& use : current_node.rhs_wholes) {
            utility::append_found(definers, use, parents);
        }
        std::sort(parents.begin(), parents.end());
        parents.erase(std::unique(parents.begin(), parents.end()), parents.end());
        parent_ids.clear();
        for (long parent : parents) {
            parent_ids.push_back(node_ids[parent]);
        }

        for (const std::string& def : current_node.lhs) {
            definers[def].push_back(node_count);
        }
        for (const std::string& def : current_node.lhs_wholes) {
            part_definers[def].push_back(node_count);
        }

        ++node_count;
        node_ids.push_back(task_system.add_node(current_node, parent_ids));
    }

    std::cout << "Number of tasks      = " << node_count << std::endl;
}

}} // namespace openmodelica::parmodelica
