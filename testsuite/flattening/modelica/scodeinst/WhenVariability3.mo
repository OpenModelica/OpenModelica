// name: WhenVariability3
// keywords: when parameter
// status: incorrect
//
// Checks that a parameter can't be assigned in a when-equation.
//

model WhenVariability3
  parameter Real r = 1.5;
equation
  when sample(0.5, 0.1) then
    r = time;
  end when;
end WhenVariability3;

// Result:
// Error processing file: WhenVariability3.mo
// [flattening/modelica/scodeinst/WhenVariability3.mo:12:5-12:13:writable] Error: Trying to assign to parameter component in r := time
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
