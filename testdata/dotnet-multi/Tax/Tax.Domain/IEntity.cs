namespace Tax.Domain
{
    public interface IEntity
    {
        Guid Id { get; set; }
    }

    public class TaxLine : IEntity
    {
        public Guid Id { get; set; }
    }

    public class PaymentService
    {
        public decimal Balance(Guid account) { return 0; }
    }
}
