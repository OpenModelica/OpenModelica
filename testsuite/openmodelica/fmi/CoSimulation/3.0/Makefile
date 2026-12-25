TEST = ../../../../rtest -v

TESTFILES = \
fmi3_cs_01.mos \
fmi3_cs_start_event_error.mos \
fmi3_cs_assert_solver_retry.mos \
fmi3_cs_chattering.mos \
fmi3_cs_cvode.mos \
fmi3_cs_delay_output_derivative.mos \
fmi3_cs_state_event.mos \
fmi3_cs_event_mode_reinit.mos \
fmi3_cs_event_mode_set.mos \
fmi3_cs_event_mode_clock.mos \
fmi3_cs_reset.mos \
fmi3_cs_exitinit_assert.mos \
fmi3_cs_step_past_stop.mos \
fmi3_cs_tolerance.mos \
fmi3_spatial.mos \
fmi3_msl_clocked_drive.mos \
fmi3_wasm_annotation_flags.mos \
fmi3_wasm_arrays.mos \
fmi3_wasm_daemode.mos \
fmi3_wasm_daemode_nores.mos \
fmi3_wasm_error_reason.mos \
fmi3_wasm_fmi2_no_platform.mos \
fmi3_wasm_logging_off.mos \
fmi3_wasm_ls_manifest.mos \
fmi3_wasm_flags_restored.mos \
fmi3_wasm_solver_libraries.mos \
fmi3_wasm_solver_me.mos \
fmi3_wasm_terminate_init.mos \
fmi3_wasm_translate_simulate.mos \
fmi_cs_daemode.mos \
fmi_cs_output_no_der.mos \
fmi_tunable_divisor.mos \
fmi_tunable_parameters.mos \
fmi_tunable_parameters_loop.mos \
fmi_tunable_parameters_state.mos

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
fmi3_spatial.py \
*.mo \
*.mos \
fmi3_cs_start_event_error.py \
fmi3_cs_assert_solver_retry.py \
fmi3_cs_delay_output_derivative.py \
fmi3_cs_state_event.py \
fmi3_cs_event_mode_reinit.py \
fmi3_cs_event_mode_set.py \
fmi3_cs_event_mode_clock.py \
fmi3_cs_reset.py \
fmi3_cs_exitinit_assert.py \
fmi3_cs_step_past_stop.py \
fmi3_cs_tolerance.py \
fmi3_wasm_logging_off.py \
fmi_tunable_divisor.py \
fmi_tunable_parameters.py \
fmi_tunable_parameters_loop.py \
fmi_tunable_parameters_state.py \
fmi3_cs_chattering.py \
Makefile \

CLEAN = `ls | grep -w -v -f deps.tmp`

.PHONY : test clean getdeps

test:
	@echo
	@echo Running tests...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) $(TESTFILES)

baseline:
	@echo
	@echo Updating badelines...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) -b $(TESTFILES)

# Cleans all files that are not listed as dependencies
clean :
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@rm -f $(CLEAN)

getdeps:
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@echo $(CLEAN) | sed -r 's/deps.txt|deps.tmp//g' | sed 's/ / \\\n/g' > deps.txt
	@echo Dependency list saved in deps.txt.

failingtest :
	@echo
	@echo Running failing tests...
	@echo
	@$(TEST) -disabled $(FAILINGTESTFILES)
