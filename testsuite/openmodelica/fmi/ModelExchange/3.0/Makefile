TEST = ../../../../rtest -v

TESTFILES = \
fmi2_and_fmi3.mos \
fmi3_array_attributes.mos \
fmi3_array_attributes_nb.mos \
fmi3_array_nonscalarized.mos \
fmi3_arrays.mos \
fmi3_arrays_scalarized.mos \
fmi3_import_me.mos \
fmi3_import_initial_event.mos \
fmi3_import_exitinit_assert.mos \
fmi3_import_boolean.mos \
fmi3_import_discrete_inputs.mos \
fmi3_arrays_approx.mos \
fmi3_arrays_start_vector.mos \
fmi3_attributes_01.mos \
fmi3_attributes_02.mos \
fmi3_binary_extobj.mos \
fmi3_builddescription.mos \
fmi3_c_daemode_me.mos \
fmi3_causalize_protected.mos \
fmi3_clocks.mos \
fmi3_adjoint_derivatives_eval.mos \
fmi3_adjoint_rectangular_eval.mos \
fmi3_adjoint_algebraic_init.mos \
fmi3_adjoint_initialization.mos \
fmi3_adjoint_parameters_eval.mos \
fmi3_adjoint_output_states_eval.mos \
fmi3_directional_derivatives.mos \
fmi3_directional_derivatives_nb_eval.mos \
fmi3_adjoint_derivatives.mos \
fmi3_configuration_mode.mos \
fmi3_state_machine.mos \
fmi3_state_machine_c_rust.mos \
fmi3_directional_derivatives.mos \
fmi3_directional_derivatives_unlisted.mos \
fmi3_documentation.mos \
fmi3_fmustate.mos \
fmi3_fmustate_bounds.mos \
fmi3_fmustate_recover.mos \
fmi3_instantiate_args.mos \
fmi3_me_exitinit_assert.mos \
fmi3_graphics.mos \
fmi3_graphics_inherited.mos \
fmi3_icon_text_bitmap.mos \
fmi3_msl_adder4.mos \
fmi3_msl_engine1a.mos \
fmi3_terminals_alias_nb.mos \
fmi3_terminals_alias.mos \
fmi3_terminals.mos \
fmi3_types.mos \
fmi3_wasm_daemode_me.mos \
fmi3_wasm_discrete_output_init.mos \
fmi3_wasm_native_record.mos \
fmi3_wasm_output_record.mos \
fmi3_wasm_record_struct.mos

# Dependency files that are not .mo .mos or Makefile
# Add them here or they will be cleaned.
DEPENDENCIES = \
*.mo \
*.mos \
*.py \
*.c \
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
	@echo Updating baselines...
	@echo
	@echo OPENMODELICAHOME=" $(OPENMODELICAHOME) "
	@$(TEST) -b $(TESTFILES)

# Cleans all files that are not listed as dependencies
clean :
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@rm -f $(CLEAN)

# Run this if you want to list out the files (dependencies).
getdeps:
	@echo $(DEPENDENCIES) | sed 's/ /\\|/g' > deps.tmp
	@echo $(CLEAN) | sed -r 's/deps.txt|deps.tmp//g' | sed 's/ / \\\n/g' > deps.txt
	@echo Dependency list saved in deps.txt.
	@echo Copy the list from deps.txt and add it to the Makefile @DEPENDENCIES

failingtest :
	@echo
	@echo Running failing tests...
	@echo
	@$(TEST) -disabled $(FAILINGTESTFILES)
