// name: ConnectTwoSources3
// keywords: connect, input, output, protected, expandable
// status: correct
//
// Valid connections with one source: protected inputs, chains of inputs, and
// expandable connectors.
//

connector RealInput = input Real;
connector RealOutput = output Real;

expandable connector Bus
end Bus;

model M
  parameter Boolean use_u;
  RealInput u if use_u;
  RealOutput y1, y2;
protected
  RealInput u_internal;
equation
  if not use_u then
    u_internal = 1;
  end if;
  connect(u, u_internal);
  connect(u_internal, y1);
  connect(u_internal, y2);
end M;

model Sensor
  Bus bus;
  RealOutput y = time;
equation
  connect(y, bus.y);
end Sensor;

model ConnectTwoSources3
  Sensor sensor;
  M m1(use_u = true);
  M m2(use_u = false);
  M m3(use_u = true);
  Bus bus;
equation
  connect(sensor.bus, bus);
  connect(bus.y, m1.u);
  connect(m2.y1, m3.u);
end ConnectTwoSources3;

// Result:
// class ConnectTwoSources3
//   Real sensor.bus.y "variable added to expandable connector";
//   Real bus.y "variable added to expandable connector";
//   Real sensor.y = time;
//   final parameter Boolean m1.use_u = true;
//   Real m1.u;
//   Real m1.y1;
//   Real m1.y2;
//   protected Real m1.u_internal;
//   final parameter Boolean m2.use_u = false;
//   Real m2.y1;
//   Real m2.y2;
//   protected Real m2.u_internal;
//   final parameter Boolean m3.use_u = true;
//   Real m3.u;
//   Real m3.y1;
//   Real m3.y2;
//   protected Real m3.u_internal;
// equation
//   m1.u_internal = m1.y2;
//   m1.u_internal = m1.y1;
//   m1.u_internal = m1.u;
//   m2.u_internal = m2.y2;
//   m2.u_internal = m2.y1;
//   m3.u_internal = m3.y2;
//   m3.u_internal = m3.y1;
//   m3.u_internal = m3.u;
//   m2.y1 = m3.u;
//   sensor.y = sensor.bus.y;
//   sensor.bus.y = bus.y;
//   sensor.bus.y = m1.u;
//   m2.u_internal = 1.0;
// end ConnectTwoSources3;
// endResult
