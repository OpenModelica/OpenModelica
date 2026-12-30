package AcausalArrays
  connector Port
    Real p;
    flow Real m_flow;
    stream Real h_outflow;
    stream Real Xi_outflow[1];
  end Port;

  model Boundary "fixed pressure, specific enthalpy and composition, at an array of ports"
    parameter Integer nPorts = 2;
    parameter Real p = 1, h = 0, Xi = 0.5;
    Port ports[nPorts];
  protected
    input Real p_internal "as the conditional inputs of the Modelica.Fluid sources";
  equation
    p_internal = p;
    for i in 1:nPorts loop
      ports[i].p = p_internal;
      ports[i].h_outflow = h;
      ports[i].Xi_outflow = {Xi};
    end for;
  end Boundary;

  model Balance
    Real p(start = 1, fixed = true);
    Real m_flow;
  equation
    der(p) = m_flow;
  end Balance;

  model Volume "the pressure of port a is the state of a protected component"
    parameter Real R = 1;
    Port a, b;
  protected
    Balance bal;
  equation
    a.p = bal.p;
    bal.m_flow = a.m_flow + b.m_flow;
    a.p - b.p = R*b.m_flow;
    a.h_outflow = inStream(b.h_outflow);
    b.h_outflow = inStream(a.h_outflow);
    a.Xi_outflow = inStream(b.Xi_outflow);
    b.Xi_outflow = inStream(a.Xi_outflow);
  end Volume;
end AcausalArrays;
