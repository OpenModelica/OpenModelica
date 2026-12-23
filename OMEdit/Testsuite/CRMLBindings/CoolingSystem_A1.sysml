// SysML v2 textual form of the architecture model CoolingSystem_A1 (D2.1.1 3.1.4).
// The editor reads it as it reads CoolingSystem_A1.architecture.json, and both give the same model.
package CoolingSystem_A1_Architecture {
  private import ScalarValues::*;
  private import SequenceFunctions::size;

  metadata def External {
    doc /* The value is given to the verification model by the architecture. */
  }

  part def Pump_A {
    attribute id : String;
    attribute NPSH_req : Real[*] ordered nonunique {
      doc /* Required NPSH against the flow, a table of 2 columns written row by row. */
      @External;
    }
    assert constraint { size(NPSH_req) % 2 == 0 }
  }

  part def CoolingSystem {
    part pump1 : Pump_A {
      :>> id = "PO1";
      :>> NPSH_req = (0, 0.5e5, 5, 1.2e5);
    }
    part pump2 : Pump_A {
      :>> id = "PO2";
      :>> NPSH_req = (0, 0.5e5, 5, 1.2e5);
    }
    part pump3 : Pump_A {
      :>> id = "PO3";
      :>> NPSH_req = (0, 0.5e5, 5, 1.2e5);
    }
  }

  part CoolingSystem_A1 : CoolingSystem;
}
