// name: ConnectTwoSources1
// keywords: connect, input, output
// status: incorrect
// cflags: --strict
//
// Two public inputs of a model are two sources of a signal,
// MLS 3.7 section 9.3.
//

connector RealInput = input Real;

model M
  parameter Boolean use_u;
  RealInput u if use_u;
  RealInput u_internal;
equation
  if not use_u then
    u_internal = 1;
  end if;
  connect(u, u_internal);
end M;

model ConnectTwoSources1
  M m(use_u = true);
end ConnectTwoSources1;

// Result:
// Error processing file: ConnectTwoSources1.mo
// [flattening/modelica/scodeinst/ConnectTwoSources1.mo:20:3-20:25:writable] Error: Connecting two signal sources while connecting m.u to m.u_internal.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
