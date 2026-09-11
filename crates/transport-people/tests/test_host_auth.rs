use transport_people::manifest::VehicleManifest;
use transport_people::peep::StaffRole;
use transport_sim::kernel::context::KernelContext;
use transport_sim::kernel::driver::{DriverError, SubsystemDriver};
use transport_sim::kernel::intent::KernelIntent;
use transport_sim::kernel::phase::Phase;
use transport_sim::kernel::Microkernel;
use transport_types::{CapabilityToken, CompanyID, Money, PersonID, ServiceId, VehicleID};
use transport_world::entities::Company;
use transport_world::map::MapSize;

struct StagingDriver {
    token: CapabilityToken,
    intent: KernelIntent,
}

impl SubsystemDriver for StagingDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Economy
    }

    fn priority(&self) -> transport_types::ServicePriority {
        transport_types::ServicePriority::NORMAL
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase == Phase::Drivers {
            ctx.stage_intent(self.token, self.intent.clone());
        }
        Ok(())
    }
}

#[test]
fn test_capability_authorization_rejects_observer_and_cross_company() {
    let company_1 = CompanyID(1);
    let company_2 = CompanyID(2);

    // Test 1: Observer token attempting to credit revenue must fail with Unauthorized
    let mut kernel = Microkernel::new(MapSize::new(10, 10));
    kernel.world.companies.insert(
        company_1,
        Company::new(company_1, "Co 1".into(), Money(1000), 0x00FF00),
    );
    kernel.register_driver(StagingDriver {
        token: CapabilityToken::Observer,
        intent: KernelIntent::CreditRevenue {
            company_id: company_1,
            amount: Money(100),
        },
    });
    let res = kernel.tick();
    assert_eq!(
        res,
        Err(DriverError::Unauthorized(CapabilityToken::Observer)),
        "Observer token must be barred from mutating company funds"
    );

    // Test 2: Cross-company attempt (Company 2 token trying to deduct from Company 1)
    let mut kernel2 = Microkernel::new(MapSize::new(10, 10));
    kernel2.world.companies.insert(
        company_1,
        Company::new(company_1, "Co 1".into(), Money(1000), 0x00FF00),
    );
    kernel2.register_driver(StagingDriver {
        token: CapabilityToken::Company(company_2),
        intent: KernelIntent::DeductCost {
            company_id: company_1,
            amount: Money(50),
        },
    });
    let res2 = kernel2.tick();
    assert_eq!(
        res2,
        Err(DriverError::Unauthorized(CapabilityToken::Company(company_2))),
        "Company 2 token cannot mutate Company 1"
    );

    // Test 3: Authorized Company token succeeds
    let mut kernel3 = Microkernel::new(MapSize::new(10, 10));
    kernel3.world.companies.insert(
        company_1,
        Company::new(company_1, "Co 1".into(), Money(1000), 0x00FF00),
    );
    kernel3.register_driver(StagingDriver {
        token: CapabilityToken::Company(company_1),
        intent: KernelIntent::CreditRevenue {
            company_id: company_1,
            amount: Money(250),
        },
    });
    assert!(kernel3.tick().is_ok());
    assert_eq!(
        kernel3.world.companies.get(&company_1).unwrap().money,
        Money(1250)
    );

    // Test 4: System token has full authority across any company
    let mut kernel4 = Microkernel::new(MapSize::new(10, 10));
    kernel4.world.companies.insert(
        company_1,
        Company::new(company_1, "Co 1".into(), Money(1000), 0x00FF00),
    );
    kernel4.register_driver(StagingDriver {
        token: CapabilityToken::System,
        intent: KernelIntent::DeductCost {
            company_id: company_1,
            amount: Money(300),
        },
    });
    assert!(kernel4.tick().is_ok());
    assert_eq!(
        kernel4.world.companies.get(&company_1).unwrap().money,
        Money(700)
    );
}

#[test]
fn test_manifest_seaworthiness_and_capacity_invariants() {
    let mut manifest = VehicleManifest::new(VehicleID(1), 2); // Capacity = 2 passengers

    // Invariant 1: Fresh vessel without crew is NOT seaworthy
    assert!(!manifest.is_seaworthy());
    assert!(!manifest.has_captain());

    // Invariant 2: Assigning deckhand only is NOT seaworthy
    manifest.add_crew(PersonID(10), StaffRole::Deckhand);
    assert!(!manifest.has_captain());
    assert!(!manifest.is_seaworthy());

    // Invariant 3: Assigning certified Captain makes vessel seaworthy
    manifest.add_crew(PersonID(11), StaffRole::Captain);
    assert!(manifest.has_captain());
    assert!(manifest.is_seaworthy());

    // Invariant 4: Boarding passengers up to capacity preserves seaworthiness
    assert!(manifest.add_passenger(PersonID(1)));
    assert!(manifest.add_passenger(PersonID(2)));
    assert_eq!(manifest.available_seats(), 0);
    assert!(manifest.is_full());
    assert!(manifest.is_seaworthy());

    // Invariant 5: Attempting to board beyond capacity is rejected cleanly
    assert!(!manifest.add_passenger(PersonID(3)));
    assert_eq!(manifest.passengers.len(), 2);
    assert!(manifest.is_seaworthy());

    // Invariant 6: Removing passenger frees seat
    assert!(manifest.remove_passenger(PersonID(1)));
    assert_eq!(manifest.available_seats(), 1);
    assert!(!manifest.is_full());
    assert!(manifest.is_seaworthy());
}
