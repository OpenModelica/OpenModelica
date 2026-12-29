// name: ConnectInvalidType4
// keywords: connect, error message
// status: incorrect
//
// The message lists the elements that only one of the connectors has.
//

model ConnectInvalidType4
  connector Pin
    Real v;
    flow Real i;
    Integer n;
  end Pin;

  connector HeatPort
    Real T;
    flow Real Q_flow;
    Integer n;
  end HeatPort;

  Pin p;
  HeatPort h;
equation
  connect(p, h);
end ConnectInvalidType4;

// Result:
// Error processing file: ConnectInvalidType4.mo
// [flattening/modelica/scodeinst/ConnectInvalidType4.mo:21:3-21:8:writable] Warning: Connector p is not balanced: The number of potential variables (2) is not equal to the number of flow variables (1).
// [flattening/modelica/scodeinst/ConnectInvalidType4.mo:22:3-22:13:writable] Warning: Connector h is not balanced: The number of potential variables (2) is not equal to the number of flow variables (1).
// [flattening/modelica/scodeinst/ConnectInvalidType4.mo:24:3-24:16:writable] Error: The connectors in connect(p, h) are not type compatible: p has 'Real v', 'flow Real i', but h has 'Real T', 'flow Real Q_flow'.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
