// name:     ConnectNonStructuralParameter1
// keywords: connect
// status:   correct
//
// Checks that parameters with Evaluate=false generates asserts like normal parameters.
//

connector Port
  parameter Real area;
  Real s;
  flow Real f;
end Port;

model Chamber
  parameter Boolean myBool = true annotation(Evaluate=false);
  parameter Real areaA = 1.0;
  parameter Real areaB = 0.8;
  Port port(
    area = if myBool then areaA else areaB);
equation
  port.s = 0;
end Chamber;

model Piston
  parameter Real area = 1.0;
  Port port(area = area);
equation
  port.f = 0;
end Piston;

model ConnectNonStructuralParameter1
  Chamber chamber;
  Piston piston;
equation
  connect(chamber.port, piston.port);
end ConnectNonStructuralParameter1;

// Result:
// class ConnectNonStructuralParameter1
//   parameter Boolean chamber.myBool = true;
//   parameter Real chamber.areaA = 1.0;
//   parameter Real chamber.areaB = 0.8;
//   parameter Real chamber.port.area = if chamber.myBool then chamber.areaA else chamber.areaB;
//   Real chamber.port.s;
//   Real chamber.port.f;
//   parameter Real piston.area = 1.0;
//   parameter Real piston.port.area = piston.area;
//   Real piston.port.s;
//   Real piston.port.f;
// equation
//   assert(abs(chamber.port.area - piston.port.area) <= 0.0, "Connected constants/parameters must be equal");
//   chamber.port.s = piston.port.s;
//   piston.port.f + chamber.port.f = 0.0;
//   chamber.port.s = 0.0;
//   piston.port.f = 0.0;
// end ConnectNonStructuralParameter1;
// endResult
