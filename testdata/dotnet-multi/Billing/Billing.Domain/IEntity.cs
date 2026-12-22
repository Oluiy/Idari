namespace Billing.Domain
{
    public interface IEntity
    {
        Guid Id { get; set; }
    }

    public class Invoice : IEntity
    {
        public Guid Id { get; set; }
        public decimal Total { get; set; }
    }

    public class Receipt : IEntity
    {
        public Guid Id { get; set; }
    }

    public class Refund : IEntity
    {
        public Guid Id { get; set; }
    }
}
